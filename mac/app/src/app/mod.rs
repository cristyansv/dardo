//! The app itself: what the user wants, what the brain says and what macOS
//! allows come together here.

mod allowing;
mod asking;
mod bringing;
mod diary;
mod hearing;
mod internet;
mod live;
mod patience;
mod recording;
mod seen;
mod session;
mod setup;
mod talking;
mod telling;
#[cfg(test)]
mod tests;
mod updating;
mod welcome;
mod whats_new;
mod yielding;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use freefall_data::{AppCheck, Lack, Recordings, SOME_APPS_ONLY};
use freefall_protocol::NackScope;
use freefall_stage::{Choices, Stage, Touch};
use freefall_text::tongue::Tongue;
use futures_util::FutureExt;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::errands::Errands;
use crate::memory::Memory;
use crate::microphone::{self, Microphone};
use crate::mind::{Mind, Thinker};
use crate::notice::Notice;
use crate::open::{self, Open};
use crate::orders::Orders;
use crate::others::Others;
use crate::ports::{Places, Ports};
use crate::settings::Settings;
use crate::shortcut::TalkKey;
use crate::show::{self, Show, now};
use crate::tasks::Tasks;
use crate::view::{Fix, Problem, Rehearsal, View};
use crate::wait::{first_of, there};
use crate::wish::Wish;
use allowing::Asked;
use diary::Noted;
use live::Live;
use patience::Patience;
use welcome::Home;
use whats_new::ToTry;

/// What there is to see before the app runs.
pub fn first_view(version: &'static str, places: &Places) -> View {
    View {
        version,
        settings: Arc::new(Settings::load(&settings_file(places))),
        has_old_tasks: tasks_file(places).exists(),
        ..View::default()
    }
}

/// Until the user quits: until nobody is left to wish for anything.
/// `view`: begins as [`first_view`].
pub async fn run(
    ports: Ports,
    wishes: UnboundedReceiver<Wish>,
    view: watch::Sender<View>,
    stage: Stage,
    touches: UnboundedReceiver<Touch>,
) {
    App::new(ports, wishes, view, stage, touches).run().await;
}

struct App {
    ports: Ports,
    wishes: UnboundedReceiver<Wish>,
    seen: watch::Sender<View>,
    view: View,
    show: Show,
    mind: Mind,
    /// `None`: nobody is there yet.
    thinker: Option<Thinker>,
    open: Option<Open>,
    microphone: Option<Microphone>,
    errands: Errands<Errand, Then>,
    tasks: Tasks,
    orders: Orders,
    memory: Memory,
    /// Of what they said or wrote last.
    tongue: Tongue,
    wants: Wants,
    /// Why nothing goes on until the user wants something again.
    broken: Option<Problem>,
    /// Why Claude Code did not come when they wanted it.
    trouble: Option<String>,
    /// They wanted to speak and macOS does not let the app hear them.
    deaf: bool,
    /// macOS lets it use the apps that the user chose, and no other.
    some_apps_only: bool,
    asked: Option<Asked>,
    live: Live,
    /// They turned it on, and do not know yet whether it hears them.
    greets: bool,
    /// The other apps that use the microphone.
    others: Others,
    /// They know that Live waits for one of those.
    knows_who: bool,
    /// Since Esc twice muted it, or unmuted it, nothing else has.
    switched_by_esc: Option<Instant>,
    /// Why Live does not go on. It is tried again.
    setback: Option<Notice>,
    patience: Patience,
    /// What they said last with the talk keys.
    said: Vec<i16>,
    recordings: Recordings,
    /// They talk to Live, or said something with the talk keys, and it is not
    /// known yet what.
    is_unheard: bool,
    /// Which they are, or why they do not work.
    talk_keys: Result<TalkKey, String>,
    /// Whether anything went on at the last two Esc.
    escaped: [bool; 2],
    home: Home,
    /// `None`: they know all of it.
    to_try: Option<ToTry>,
    /// What `freefall doctor` knows of the app.
    check: Option<AppCheck>,
    noted: Noted,
    /// When somebody last did something, or it did something for them.
    stirred: Instant,
    /// A newer version waits until nobody would notice.
    is_due: bool,
    /// A newer version has its place, and begins once this one is gone.
    is_replaced: bool,
}

/// What the user wants now. It happens as soon as it can.
#[derive(Default)]
struct Wants {
    request: Option<Request>,
    /// They hold the talk keys.
    talks: bool,
    /// Since when. In Live too, which hears them without.
    pressed: Option<Instant>,
}

enum Request {
    Ask(String),
    /// Only to see what it would do.
    Rehearse(String),
}

#[derive(PartialEq)]
enum Errand {
    Providers,
    /// What the record has of the days before.
    Orders,
    Claude,
    Internet,
    /// Until it is sure that there is none.
    Offline,
    /// Who else uses the microphone.
    Others,
    /// Until one of them counts, or does not any more.
    OthersCount,
    Download,
    /// What the user said, as this Mac understands it.
    Words,
    /// They are about to allow something.
    Permissions,
    /// To show them where it lives.
    Home,
    /// What Live lacks.
    Lacks,
    SignIn,
    /// Until it is fetched again.
    SpeechModel,
    /// A pause, and then what failed.
    Again,
    Updates,
    /// To look for a moment for the newer version.
    Gap,
    Install,
    /// What they say, for as long as it is recorded.
    Phrases,
    /// To see how much is recorded, without what is too old.
    Recordings,
    /// Until more of it is.
    OldRecordings,
    DeleteRecordings,
}

/// What comes of an errand.
type Then = Box<dyn FnOnce(&mut App)>;

fn then(change: impl FnOnce(&mut App) + 'static) -> Then {
    Box::new(change)
}

enum Event {
    /// `None`: the user quits.
    Wish(Option<Wish>),
    Session(open::News),
    Microphone(microphone::News),
    Show(show::News),
    Mind(Result<Thinker, String>),
    Errand(Then),
}

impl App {
    fn new(
        ports: Ports,
        wishes: UnboundedReceiver<Wish>,
        seen: watch::Sender<View>,
        stage: Stage,
        touches: UnboundedReceiver<Touch>,
    ) -> App {
        let mut view = seen.borrow().clone();
        view.speech = ports.brains.speech_models();
        // They were told before this start: once is enough.
        let checked = AppCheck::load(&ports.env.home());
        let some_apps_only = checked.is_some_and(|(check, _)| check.some_apps_only);
        let memory = Memory::load(&memory_file(&ports.places));
        let mut tongue = Tongue::default();
        tongue.hears(&memory.context());
        let known = view.settings.welcomed.then_some(view.settings.known_news);
        let mut app = App {
            mind: Mind::new(ports.brains.clone(), ports.env.clone()),
            show: Show::new(stage, touches, ports.mac.desk()),
            tasks: Tasks::default(),
            orders: Orders::default(),
            memory,
            recordings: Recordings::in_folder(ports.places.folder.join("voice")),
            to_try: known.and_then(ToTry::after),
            tongue,
            ports,
            wishes,
            seen,
            view,
            thinker: None,
            open: None,
            microphone: None,
            errands: Errands::default(),
            wants: Wants::default(),
            broken: None,
            trouble: None,
            deaf: false,
            some_apps_only,
            asked: None,
            live: Live::default(),
            greets: false,
            others: Others::default(),
            knows_who: false,
            switched_by_esc: None,
            setback: None,
            patience: Patience::default(),
            said: vec![],
            is_unheard: false,
            talk_keys: Ok(TalkKey::ControlTwice),
            escaped: [false; 2],
            home: Home::default(),
            check: None,
            noted: Noted::default(),
            stirred: Instant::now(),
            is_due: false,
            is_replaced: false,
        };
        app.look_at_permissions();
        app.watch_internet();
        app.watch_others();
        app.show_as_chosen();
        app.say_if_updated();
        app.look_at_recordings();
        app
    }

    async fn run(mut self) {
        self.begin_diary();
        while !self.is_replaced {
            self.settle().await;
            self.publish();
            self.note_changes();
            let event = self.next().await;
            if event.is_life() {
                self.stirred = Instant::now();
            }
            self.note(&event);
            match event {
                Event::Wish(Some(wish)) => self.wish(wish),
                Event::Wish(None) => break,
                Event::Session(news) => self.told(news).await,
                Event::Microphone(news) => self.heard(news),
                Event::Show(news) => self.touched(news),
                Event::Mind(news) => self.thinks(news).await,
                Event::Errand(then) => then(&mut self),
            }
        }
        self.leave().await;
        self.end_diary();
    }

    async fn next(&mut self) -> Event {
        loop {
            let event = first_of([
                self.wishes.recv().map(Event::Wish).boxed_local(),
                there(self.open.as_mut().map(Open::next))
                    .map(Event::Session)
                    .boxed_local(),
                there(self.microphone.as_mut().map(Microphone::next))
                    .map(Event::Microphone)
                    .boxed_local(),
                self.show.next().map(Event::Show).boxed_local(),
                self.mind.next().map(Event::Mind).boxed_local(),
                self.errands.next().map(Event::Errand).boxed_local(),
            ])
            .await;
            match event {
                // Many times a second, and nothing follows from it here.
                Event::Microphone(microphone::News::Sound {
                    samples,
                    level,
                    is_back: false,
                }) if !self.begins_live() => self.pass_on(&samples, level),
                event => return event,
            }
        }
    }

    fn wish(&mut self, wish: Wish) {
        match wish {
            Wish::Ask(text) => self.ask(&text),
            Wish::Rehearse(text) => self.rehearse(text),
            Wish::Talk(on) => self.talk(on),
            Wish::Live(on) => self.switch_live(on),
            Wish::Stop => self.stop(),
            Wish::Again => self.try_again(),
            Wish::Agree(yes) => self.agree(yes),
            Wish::Change(change) => self.change(change),
            Wish::Claude => self.bring_claude(),
            Wish::Allow => self.allow(),
            Wish::OpenSystemSettings => self.open_system_settings(),
            Wish::SeePermissions => self.look_at_permissions(),
            Wish::SeeVersion => self.ports.updates.look_now(),
            Wish::Forget => self.forget(),
            Wish::DeleteRecordings => self.delete_recordings(),
            Wish::TalkKeys(keys) => self.talk_keys = keys,
            Wish::Icon(icon) => self.found_home(icon),
            Wish::Menu(is_open) => self.home.is_open = is_open,
        }
    }

    /// Makes what there is what the user wants.
    async fn settle(&mut self) {
        if let Some(words) = self.mind.learned() {
            self.change(|settings| settings.words = words);
        }
        self.mind.choose(&self.view.settings);
        let plan = self.plan();
        let fits = |open: &Open| plan.as_ref() == Some(&open.plan);
        if !self.open.as_ref().is_some_and(fits) {
            self.leave().await;
            if let Some(plan) = plan {
                self.enter(plan);
            }
        }
        if self.wants_anything()
            && let Some(problem) = self.blocked()
        {
            self.give_up(&problem.notice);
        }
        self.follow_others();
        self.follow_voice();
        self.record_voice();
        // What they say may be a no to what is about to happen.
        let talks = self.is_unheard || self.wants.pressed.is_some();
        self.show.stage.hold(talks, now());
        self.show_internet();
        self.fetch_speech_model();
        self.look_for_needs();
        self.look_for_updates();
        self.look_for_a_gap();
        self.hint();
        self.show_whats_new();
        self.deliver();
    }

    fn wants_anything(&self) -> bool {
        self.wants.request.is_some() || self.wants.talks
    }

    fn give_up(&mut self, why: &Notice) {
        if matches!(self.wants.request, Some(Request::Rehearse(_))) {
            self.view.rehearsal = Some(Rehearsal::Failed(why.full.clone()));
        }
        self.wants = Wants::default();
        self.notify(why);
    }

    fn stop(&mut self) {
        if let Some(open) = &self.open {
            open.session.stop(NackScope::Escape);
        }
        // Nothing that they said until now is for what comes next, which Live
        // goes on to hear.
        self.wants = Wants::default();
        self.microphone.take_if(|microphone| !microphone.is_live());
        self.said.clear();
        self.is_unheard = false;
        self.errands.cancel(&Errand::Words);
        self.ports.sound.hush();
        if self.rehearses() {
            self.view.rehearsal = Some(Rehearsal::Failed("You stopped it.".into()));
        }
        self.show.stage.cancel_preview(now());
    }

    /// What went wrong may not go wrong any more.
    fn try_again(&mut self) {
        self.setback = None;
        self.patience = Patience::default();
        self.errands.cancel(&Errand::Again);
        self.look_at_permissions();
        if self
            .view
            .problem
            .as_ref()
            .is_some_and(|problem| problem.fix == Fix::Models)
        {
            self.look_at_models();
        }
        if self.open.is_some() {
            return;
        }
        let failed = self.thinker.take_if(|thinker| thinker.brain.is_err()).is_some();
        let broke = self.broken.take().is_some();
        if failed || (broke && self.thinker.is_none()) {
            self.mind.again();
        }
    }

    /// Something they have to know: a line beside the companion, and all of it
    /// where they can read it.
    fn notify(&mut self, notice: &Notice) {
        self.show.stage.error(&notice.short, now());
        if notice.has_more() {
            self.show.stage.say(&notice.full, now());
        }
    }

    /// Whatever goes wrong with a file, the app goes on.
    fn saved(&mut self, what: &str, done: io::Result<()>) {
        if let Err(why) = done {
            let why = freefall_kernel::private::reason(&why);
            self.notify(&Notice::new(
                &format!("Could not save {what}"),
                format!("Freefall could not save {what}: {why}."),
            ));
        }
    }
}

fn missing(lack: Lack) -> Problem {
    Problem {
        notice: Notice::new(&format!("Turn on {} for Freefall", lack.name()), lack.fix()),
        fix: Fix::Allow(lack),
    }
}

/// It stops nothing: in an app they chose it can still work.
fn some_apps_only() -> Problem {
    Problem {
        notice: Notice::new("Freefall may use only the apps you chose", SOME_APPS_ONLY),
        fix: Fix::OpenSettings,
    }
}

fn choices(settings: &Settings) -> Choices {
    Choices {
        companion: settings.companion,
        follows_pointer: settings.follows_pointer,
        speed: settings.speed,
        text_size: settings.text_size,
        speaks: settings.speaks,
        drawings_seen: settings.drawings_seen,
        companion_seen: settings.sees_itself,
    }
}

fn settings_file(places: &Places) -> PathBuf {
    places.folder.join("settings.json")
}

fn tasks_file(places: &Places) -> PathBuf {
    places.folder.join("tasks.json")
}

fn memory_file(places: &Places) -> PathBuf {
    places.folder.join("memory.json")
}
