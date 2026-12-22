//! The app itself: what the user wants, what the brain says and what macOS
//! allows come together here.

mod asking;
mod setup;
mod talking;
mod telling;
#[cfg(test)]
mod tests;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use freefall_data::{AppCheck, Lack};
use freefall_kernel::config::split_spec;
use freefall_protocol::{Label, NackScope};
use freefall_stage::{Choices, Stage, Touch};
use freefall_voice::Permission;
use futures_util::FutureExt;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;

use crate::errands::Errands;
use crate::memory::Memory;
use crate::microphone::{self, Microphone};
use crate::mind::{Mind, Thinker};
use crate::notice::Notice;
use crate::open::{self, Open};
use crate::ports::{Places, Ports};
use crate::session::Plan;
use crate::settings::Settings;
use crate::sharing::Sharing;
use crate::show::{self, Show, now};
use crate::tasks::Tasks;
use crate::view::{Fix, Problem, Rehearsal, Talk, View};
use crate::wait::{first_of, there};
use crate::wish::Wish;

/// What there is to see before the app runs.
pub fn first_view(places: &Places) -> View {
    View {
        settings: Arc::new(Settings::load(&settings_file(places))),
        tasks: Tasks::load(&tasks_file(places)).all(),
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
    memory: Memory,
    wants: Wants,
    /// Why nothing goes on until the user wants something again.
    broken: Option<Problem>,
    /// They wanted to speak and macOS does not let the app hear them.
    deaf: bool,
    /// With whom Live is on, and how many pictures a second they get.
    live: Option<(String, Option<f64>)>,
    /// What they said last with the talk keys.
    said: Vec<i16>,
    /// Why the shortcut to talk does not work.
    talk_problem: Option<String>,
    /// The brain does not know of a speech model that is here, or is not any
    /// more. It looks for them when it starts.
    is_stale: bool,
    /// What `freefall doctor` knows of the app.
    check: Option<AppCheck>,
}

/// What the user wants now. It happens as soon as it can.
#[derive(Default)]
struct Wants {
    request: Option<Request>,
    /// They hold the talk keys.
    talks: bool,
    live: bool,
}

enum Request {
    Ask(String),
    /// Only to see what it would do.
    Rehearse(String),
}

#[derive(PartialEq)]
enum Errand {
    Providers,
    Key,
    Download,
    /// What the user said, as this Mac understands it.
    Words,
    Permissions,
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
        view.keys = ports.secrets.names().into_iter().collect();
        view.speech = ports.brains.speech_models();
        let keys = view.keys.clone();
        let mut app = App {
            mind: Mind::new(ports.brains.clone(), ports.secrets.clone(), ports.env.clone(), keys),
            show: Show::new(stage, touches, ports.mac.desk()),
            tasks: Tasks::new(view.tasks.clone()),
            memory: Memory::load(&memory_file(&ports.places)),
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
            deaf: false,
            live: None,
            said: vec![],
            talk_problem: None,
            is_stale: false,
            check: None,
        };
        app.look_at_permissions();
        app.show_as_chosen();
        app
    }

    async fn run(mut self) {
        loop {
            self.settle().await;
            self.publish();
            match self.next().await {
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
                }) => self.pass_on(&samples, level),
                event => return event,
            }
        }
    }

    fn wish(&mut self, wish: Wish) {
        match wish {
            Wish::Ask(text) => self.ask(&text),
            Wish::Rehearse(text) => self.rehearse(text),
            Wish::Talk(on) => self.talk(on),
            Wish::Live(on) => self.go_live(on),
            Wish::Stop => self.stop(),
            Wish::Again => self.try_again(),
            Wish::Agree(yes) => self.agree(yes),
            Wish::Insert => self.insert_card(),
            Wish::CloseCard => self.view.card = None,
            Wish::Change(change) => self.change(change),
            Wish::TryVoice => self.read_aloud("Hi, I'm Freefall. Hold the talk keys and tell me what to do."),
            Wish::Key(name, key) => self.keep_key(name, key),
            Wish::Allow(permission) => self.allow(permission),
            Wish::SeePermissions => self.look_at_permissions(),
            Wish::SeeModels => self.look_at_models(),
            Wish::Download(spec) => self.download(spec),
            Wish::CancelDownload => self.cancel_download(),
            Wish::Delete(spec) => self.delete(&spec),
            Wish::Note { app, text } => self.note(|notes| notes.add(&app, &text).map(drop)),
            Wish::ForgetNotes(app) => self.note(|notes| notes.remove(&app).map(drop)),
            Wish::ForgetMemory => self.forget_memory(),
            Wish::ForgetTasks => self.forget_tasks(),
            Wish::TalkKeys(problem) => self.talk_problem = problem,
        }
    }

    /// Makes what there is what the user wants.
    async fn settle(&mut self) {
        self.mind.choose(&self.view.settings);
        if self.is_stale && self.tasks.active().is_none() {
            self.is_stale = false;
            self.mind.again();
        }
        let plan = self.plan();
        let fits = |open: &Open| plan.as_ref().is_some_and(|plan| open.plan.serves(plan));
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
        self.follow_voice();
        self.deliver();
    }

    fn wants_anything(&self) -> bool {
        self.wants.request.is_some() || self.wants.talks || self.wants.live
    }

    fn give_up(&mut self, why: &Notice) {
        if matches!(self.wants.request, Some(Request::Rehearse(_))) {
            self.view.rehearsal = Some(Rehearsal::Failed(why.full.clone()));
        }
        self.wants = Wants::default();
        self.notify(why);
    }

    /// The session there should be. `None`: there can be none now.
    fn plan(&self) -> Option<Plan> {
        let can = self.thinker.is_some() && self.blocked().is_none() && self.agreed(false);
        let plan = Plan::of(&self.view.settings);
        can.then(|| if self.rehearses() { plan.rehearsed() } else { plan })
    }

    fn rehearses(&self) -> bool {
        self.view.rehearsal == Some(Rehearsal::Runs)
    }

    fn enter(&mut self, plan: Plan) {
        let Some(Ok(brain)) = self.thinker.as_ref().map(|thinker| &thinker.brain) else {
            return;
        };
        match Open::new(plan, &**brain, self.ports.mac.clone(), self.view.settings.tolerance) {
            Ok(open) => {
                self.open = Some(open);
                self.view.doing = Some(Label::Listening);
                self.tell_memory();
            }
            Err(why) => {
                self.broken = Some(Problem {
                    notice: Notice::new("Freefall could not stop for you", why),
                    fix: Fix::Again,
                });
            }
        }
    }

    /// Nothing of the session goes on, and nothing that it brought. Why, if it
    /// was the brain that ended it.
    async fn leave(&mut self) -> Option<String> {
        let open = self.open.take()?;
        self.ports.sound.hush();
        self.microphone = None;
        self.live = None;
        self.view.doing = None;
        self.tasks.new_session();
        let stage = &mut self.show.stage;
        stage.answered(false, now());
        stage.cancel_preview(now());
        stage.label(Label::Listening, now());
        open.close().await
    }

    async fn thinks(&mut self, news: Result<Thinker, String>) {
        self.leave().await;
        self.broken = None;
        match news {
            Ok(thinker) => {
                self.thinker = Some(thinker);
                self.look_at_models();
                self.read_notes();
            }
            Err(why) => {
                self.thinker = None;
                self.broken = Some(Problem {
                    notice: Notice::new("Your settings file has a mistake", why),
                    fix: Fix::Again,
                });
            }
        }
    }

    /// Why nothing can be done, however long the user waits.
    fn blocked(&self) -> Option<Problem> {
        let brain = self.thinker.as_ref().and_then(|thinker| thinker.brain.as_ref().err());
        let brain = brain.map(|why| Problem {
            notice: Notice::new("Pick another model", why),
            fix: Fix::Models,
        });
        let lacks = [Lack::Screen, Lack::Accessibility];
        let lack = lacks.into_iter().find(|lack| self.view.lacks.contains(lack));
        self.broken.clone().or(brain).or_else(|| lack.map(missing))
    }

    /// With everybody that Live needs, or without.
    fn sharing(&self, live: bool) -> Option<Sharing> {
        let thinker = self.thinker.as_ref()?;
        Some(Sharing::of(&thinker.config, live))
    }

    fn agreed(&self, live: bool) -> bool {
        let agreed = self.view.settings.agreed.as_ref();
        self.sharing(live).is_some_and(|sharing| sharing.is_agreed(agreed))
    }

    /// They have to agree to what is sent before what they want can happen.
    fn asks(&self) -> bool {
        self.thinker.is_some() && !(self.agreed(false) && (!self.wants.live || self.agreed(true)))
    }

    /// Something they have to know: a line beside the companion, and all of it
    /// where they can read it.
    fn notify(&mut self, notice: &Notice) {
        self.mention(notice);
        if notice.has_more() {
            self.view.card = Some(asking::problem_card(notice));
        }
    }

    fn mention(&mut self, notice: &Notice) {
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

    /// Fills in what follows from the rest, and shows it if it is new.
    fn publish(&mut self) {
        let config = self.thinker.as_ref().map(|thinker| thinker.config.clone());
        let chosen = config.as_ref().map(|config| split_spec(&config.provider).0);
        let provider = self
            .view
            .providers
            .iter()
            .find(|one| Some(&one.vendor) == chosen.as_ref());
        let provider = provider.and_then(|provider| {
            let why = provider.problem.as_ref()?;
            Some(Problem {
                notice: Notice::new(&format!("{} is not ready", provider.name), why),
                fix: Fix::Models,
            })
        });
        let deaf = self.deaf.then(|| missing(Lack::Microphone));
        let problem = self.blocked().or(provider).or(deaf);
        let works = |fix: Fix| {
            let mut others = self.view.providers.iter();
            let other = others.find(|one| one.problem.is_none() && Some(&one.vendor) != chosen.as_ref());
            other.filter(|_| fix == Fix::Models).cloned()
        };
        let offer = problem.as_ref().and_then(|problem| works(problem.fix));
        let (sharing, asks) = (self.sharing(self.wants.live), self.asks());
        let talk = self.talks();
        let view = &mut self.view;
        (view.problem, view.offer, view.sharing, view.asks, view.talk) = (problem, offer, sharing, asks, talk);
        view.tasks = self.tasks.all();
        if let (Some(config), Some(thinker)) = (&config, &self.thinker) {
            view.model.clone_from(&config.provider);
            let listener = match &*config.stt {
                "off" => &config.local_stt,
                stt => stt,
            };
            listener.clone_into(&mut view.listener);
            view.remarks.clone_from(&thinker.config.notes);
        }
        self.seen.send_if_modified(|seen| {
            let is_new = *seen != self.view;
            if is_new {
                seen.clone_from(&self.view);
            }
            is_new
        });
        self.write_check();
    }

    fn talks(&self) -> Talk {
        let hears = self.microphone.as_ref().filter(|microphone| microphone.is_open());
        match (hears, &self.live) {
            (Some(microphone), _) if !microphone.is_live() => Talk::Held,
            (_, Some((with, fps))) => Talk::Live {
                with: with.clone(),
                fps: *fps,
            },
            _ if self.wants.live => Talk::LiveStarts,
            _ => Talk::Off,
        }
    }

    /// For `freefall doctor`, which macOS tells nothing about the app.
    fn write_check(&mut self) {
        let Some(thinker) = &self.thinker else { return };
        let config = &thinker.config;
        let names = config.missing_key(&config.provider);
        let names = names.and_then(|vendor| config.key_envs.get(&vendor));
        let check = AppCheck {
            app: self.ports.places.app.clone(),
            lacks: self.view.lacks.clone(),
            shortcut_problem: self.talk_problem.clone(),
            model: config.provider.clone(),
            missing_key: names.and_then(|names| names.first()).cloned(),
        };
        if self.check.as_ref() != Some(&check) {
            // It is only for when something else does not work.
            let _ = check.save(&self.ports.env.home());
            self.check = Some(check);
        }
    }

    fn stop(&mut self) {
        self.wants.request = None;
        self.errands.cancel(&Errand::Words);
        self.ports.sound.hush();
        self.inserted("Insert did not run");
        if self.rehearses() {
            self.view.rehearsal = Some(Rehearsal::Failed("You stopped it.".into()));
        }
        if let Some(open) = &self.open {
            open.session.stop(NackScope::Escape);
        }
        self.show.stage.cancel_preview(now());
    }

    /// What went wrong may not go wrong any more.
    fn try_again(&mut self) {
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
        self.look_at_permissions();
        let failed = self.thinker.take_if(|thinker| thinker.brain.is_err()).is_some();
        let broke = self.broken.take().is_some();
        if failed || (broke && self.thinker.is_none()) {
            self.mind.again();
        }
    }
}

fn missing(lack: Lack) -> Problem {
    Problem {
        notice: Notice::new(&format!("Turn on {} for Freefall", lack.name()), lack.fix()),
        fix: Fix::Allow(lack),
    }
}

fn permission(lack: Lack) -> Permission {
    match lack {
        Lack::Screen => Permission::Screen,
        Lack::Accessibility => Permission::Accessibility,
        Lack::Microphone => Permission::Microphone,
    }
}

fn choices(settings: &Settings) -> Choices {
    Choices {
        companion: settings.companion,
        follows_pointer: settings.follows_pointer,
        speed: settings.speed,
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
