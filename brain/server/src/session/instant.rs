//! Tasks whose words say what to do: "scroll down", "next tab", "open
//! example.com", "type hello". No model plans them. Their lines go past the
//! safety gate like any other.

use std::rc::Rc;
use std::time::Duration;

use freefall_gate::{is_password, sends_with_return, takes_text};
use freefall_instant::{self as phrases, Intent, Situation, did_not_run, pixel_at, recognize};
use freefall_lines::called::fit;
use freefall_lines::{Element, Tab, quote};
use freefall_live::Ordered;
use freefall_planner::{Ended, How, WHY_BEHIND, lists_names, told_behind, told_unread, why_unread};
use freefall_protocol::brain::{Point, Unread};
use freefall_protocol::{Mode, NotDone, Say, ev};
use freefall_text::tongue::Tongue;

use super::asked::{Asked, Cause};
use super::floor::Turn;
use super::workplace::{INTERRUPTED, Workplace};

/// Of an error the app shows as one about such a command.
pub const CODE: &str = "instant";

/// How long a text waits to hear what has the keys. A model that looks for its
/// place takes longer than most apps on a busy computer.
const SAYS_WITHIN: Duration = Duration::from_secs(2);
/// How long a text waits for the screen, if it needs it.
const COMES_WITHIN: Duration = Duration::from_secs(15);

const LATE: &str = "The Mac is busy: the picture is late.";
const WENT_ON: &str = "You went on elsewhere, so I did not type this.";

pub struct Instant {
    title: String,
    intent: Intent,
    /// Where the user pointed when they said it.
    pointer: Option<Point>,
    overheard: bool,
}

impl Instant {
    /// `None`: a model has to read it. `overheard`: by a microphone that is
    /// always open.
    pub fn read(title: &str, pointer: Option<Point>, overheard: bool, place: &Workplace) -> Option<Instant> {
        let intent = in_situation(overheard, place, |situation| recognize(title, situation));
        intent.map(|intent| Instant {
            title: title.into(),
            intent,
            pointer,
            overheard,
        })
    }

    /// What an app asks in front of the user, once everything has stopped: they
    /// said "cancel". `was_busy`: that may have been for what was under way here,
    /// so nothing goes that somebody may have written in. `None`: the app cannot.
    pub fn cancels(words: &str, was_busy: bool, place: &Workplace) -> Option<Instant> {
        let can = place.terms.can("cancel") && place.terms.mode() != Mode::Guide;
        can.then(|| Instant {
            title: words.into(),
            intent: Intent::Cancel { any: !was_busy },
            pointer: None,
            overheard: false,
        })
    }

    /// In the words of the user.
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn is_harmless(&self) -> bool {
        self.intent.is_harmless()
    }

    /// They said to send what was written before, and that is all of it.
    pub fn sends(&self) -> bool {
        self.intent == Intent::Send { may_go_on: false }
    }

    pub fn needs_an_app(&self) -> bool {
        self.intent.needs_an_app()
    }

    /// What its lines are for. `by_user`: the words are theirs.
    pub fn cause(&self, by_user: bool) -> Cause {
        let cause = match &self.intent {
            _ if !by_user => Cause::default(),
            Intent::Type(dictation) if dictation.is_sent => Cause::this_message(),
            Intent::Send { .. } => Cause::this_message(),
            Intent::Type(_) => Cause::this_text(),
            _ => Cause::this_line(),
        };
        Cause {
            blind: !self.intent.needs_the_screen(),
            ..cause
        }
    }

    /// Do it in this turn. The answer is what came of it.
    pub async fn run(&self, place: &Rc<Workplace>, turn: Turn) -> Ordered {
        let came = match self.lines(place).await {
            Ok(Some(lines)) => {
                let ended = place.act(Rc::new(turn), Asked::once(self.cause(true)), lines).await;
                self.came(place, ended.map_err(|refusal| refusal.to_string())).await
            }
            Ok(None) => Ordered::Unknown {
                why: self.has_no_place(),
                tried: None,
            },
            Err(why) => Ordered::Failed(why),
        };
        match came {
            // It has stopped what they wanted to stop, and mostly nothing else was
            // there.
            Ordered::Failed(_) if matches!(self.intent, Intent::Cancel { .. }) => Ordered::Nothing,
            came => came,
        }
    }

    /// Its lines, for the screen as it is now. `None`: a model has to find
    /// where a text goes, or how it is sent. The error is for the user.
    pub async fn lines(&self, place: &Workplace) -> Result<Option<Vec<String>>, String> {
        if place.terms.mode() == Mode::Guide && self.intent != Intent::Clear {
            return Err(did_not_run(&self.title, NotDone::GuideMode.as_str()));
        }
        if matches!(self.intent, Intent::Type(_)) && !self.has_a_place(place).await? {
            return Ok(None);
        }
        // Elsewhere a button does it, or other keys.
        let sends = matches!(self.intent, Intent::Send { .. });
        if sends && !keys(place).await.is_some_and(|field| sends_with_return(&field)) {
            return Ok(None);
        }
        let screen = &place.screen;
        if self.intent.needs_the_screen() || screen.ring.newest().is_none() {
            screen.fresh().await.map_err(|_| unseen(place))?;
        }
        let frame = screen.ring.newest().ok_or_else(|| unseen(place))?;
        let pointer = self.pointer.as_ref().and_then(|point| pixel_at(point, &frame));
        self.intent.lines(&frame, pointer).map(Some).map_err(|e| e.to_string())
    }

    /// Whether what is typed now lands in a text. Nobody has to see the screen
    /// for that when the app says what has the keys. But a password, and a text
    /// whose place a model has to find, wait for the screen.
    async fn has_a_place(&self, place: &Workplace) -> Result<bool, String> {
        let (app, field) = (place.app(), keys(place).await);
        let takes_it = match &field {
            Some(field) => takes_text(field),
            // Whoever turned to Freefall to say it knows where the caret is.
            None => !self.overheard,
        };
        let is_secret = field.as_ref().is_some_and(is_password);
        let screen = &place.screen;
        let is_open = takes_it && field.is_some() && !is_secret && screen.ring.newest().is_some();
        if is_open || screen.is_seen() {
            return Ok(takes_it);
        }
        if !screen.comes(COMES_WITHIN).await {
            let why = unseen(place);
            return Err(if is_secret { why } else { self.give_back(place, why) });
        }
        // They may have gone on, and it was not meant for where they are now.
        let stays = (app, field) == (place.app(), keys(place).await);
        if takes_it && !stays {
            let text = self.give_back(place, WENT_ON.into());
            place.client.wire.tell(ev::SAY, &Say { text });
        }
        Ok(takes_it && stays)
    }

    /// What was dictated and is typed nowhere is not lost: the user gets all of
    /// it, and next to it `why`. The answer is what is left to tell them.
    pub fn give_back(&self, place: &Workplace, why: String) -> String {
        let Intent::Type(dictation) = &self.intent else {
            return why;
        };
        if place.terms.can("draw") {
            place.show_card(&dictation.text);
        } else if !why.contains(&dictation.text) {
            return format!("{why} “{}”", dictation.text);
        }
        why
    }

    /// No model could look for the place of the text.
    pub fn has_no_place(&self) -> String {
        did_not_run(&self.title, "click where the text goes, and say it again")
    }

    /// What came of it, by how its lines `ended`.
    pub async fn came(&self, place: &Workplace, ended: Result<Vec<Ended>, String>) -> Ordered {
        let failed = |why: &str| Ordered::Failed(did_not_run(&self.title, why));
        let lost = |why: &str| Ordered::Failed(self.give_back(place, did_not_run(&self.title, why)));
        let unknown = |why: &str, tried| Ordered::Unknown {
            why: did_not_run(&self.title, why),
            tried,
        };
        let lines = match ended {
            Ok(lines) if lines.is_empty() => return failed("stopped"),
            Ok(lines) => lines,
            Err(why) if why == INTERRUPTED => return failed(&why),
            Err(why) => return lost(&why),
        };
        let refused = lines.iter().enumerate().find_map(|(n, line)| match &line.how {
            How::Ran | How::MadeWay | How::StayedBehind | How::WouldAsk => None,
            How::Denied(_) => Some(failed("blocked by the safety gate")),
            How::Answered(_) => Some(failed("you said something else")),
            How::Skipped(why) => Some(failed(why)),
            How::Failed(why) => Some(match NotDone::of(why) {
                // "Abre internet": nobody has an app or a folder of that name.
                Some(NotDone::OpenNotFound) if !lists_names(why) => unknown(why, None),
                // With the names of those that are there, to find the one they mean.
                Some(NotDone::OpenNotFound | NotDone::NoTab) => unknown(why, Some(self.did(line))),
                // Somebody has to look at what is there now.
                Some(NotDone::NotClosed | NotDone::AsksFirst) => unknown(why, Some(self.did(line))),
                Some(NotDone::Compacting) => self.waits(Unread::Compacting),
                // A text is in the first line, and Return may come after it.
                _ if n == 0 => lost(why),
                _ => failed(why),
            }),
        });
        if let Some(refused) = refused {
            return refused;
        }
        if let Some(unread) = place.client.unread().await {
            return self.waits(unread);
        }
        if lines.iter().any(|line| line.how == How::StayedBehind) {
            return Ordered::Waits {
                why: WHY_BEHIND,
                told: told_behind(Tongue::of(&self.title)),
            };
        }
        let ran: Vec<String> = lines.iter().map(|line| self.did(line)).collect();
        Ordered::Done(ran.join(", "))
    }

    /// A line and what came of it, for a model. None knows the one that cancels.
    fn did(&self, line: &Ended) -> String {
        match self.intent {
            Intent::Cancel { .. } => format!("cancel what an app asks in front of them ({})", line.how),
            _ => line.to_string(),
        }
    }

    /// Nobody must believe that it was sent.
    fn waits(&self, unread: Unread) -> Ordered {
        Ordered::Waits {
            why: why_unread(unread),
            told: told_unread(unread, Tongue::of(&self.title)),
        }
    }
}

/// The line that a request begins with and that needs no model, when the rest
/// needs one: it opens an app that is there, or goes to what is open. The app may
/// be slow to say so, and then the model writes that line like the others.
pub async fn first_step(words: &str, overheard: bool, place: &Workplace) -> Option<String> {
    if place.terms.mode() != Mode::Drive || !place.terms.can("ax.app") {
        return None;
    }
    let step = in_situation(overheard, place, |situation| phrases::first_step(words, situation))?;
    let is_open = |name: &str| place.config.open.list().iter().any(|there| fit(name, there).is_some());
    match step {
        Intent::Open(name) if place.client.has_app(&name).await => Some(format!("open {}", quote(&name))),
        Intent::Tab(Tab::Named(name)) if is_open(&name) => Some(format!("tab {}", quote(&name))),
        _ => None,
    }
}

/// `overheard`: by a microphone that is always open.
fn in_situation<T>(overheard: bool, place: &Workplace, read: impl FnOnce(&Situation) -> T) -> T {
    let app = place.app();
    let (open, apps) = (place.config.open.list(), place.config.apps.list());
    read(&Situation {
        platform: place.terms.platform,
        app: app.as_deref(),
        now: place.clock.now(),
        last: place.client.last.borrow().clone(),
        overheard,
        open: &open,
        apps: &apps,
    })
}

/// What has the keys, of an app that can tell.
async fn keys(place: &Workplace) -> Option<Element> {
    match place.terms.can("ax.focus") {
        true => place.client.focused(place.clock, SAYS_WITHIN).await,
        false => None,
    }
}

/// Why nobody can see the screen, for the user.
fn unseen(place: &Workplace) -> String {
    let hold = &place.screen.hold;
    match hold.is_on() {
        true => format!("Nothing was done: the app stopped sending the screen ({}).", hold.why()),
        false => LATE.into(),
    }
}

#[cfg(test)]
mod tests {
    use freefall_instant::Last;
    use freefall_kernel::Config;
    use freefall_kernel::testing::ScriptedModel;
    use freefall_lines::testing::line;
    use freefall_protocol::Origin;
    use serde_json::{Value, json};
    use tokio::task::JoinHandle;
    use tokio::time::sleep;

    use super::*;
    use crate::session::planning::{How as Way, Wanted};
    use crate::session::testing::{World, judged, judged_by_words, named};

    /// A session whose model must not be asked: it has no key.
    fn world(asked: Value) -> World {
        let config = Config {
            provider: "openai:x".into(),
            ..judged()
        };
        World::with(asked, ScriptedModel::new([""; 0]), config)
    }

    async fn ask(world: &World, wanted: Wanted) {
        world.session.planning.start(wanted).unwrap().work.await.unwrap();
        // Let the app do the last of it, and read what comes after.
        sleep(Duration::from_millis(50)).await;
    }

    async fn say(world: &World, words: &str) {
        ask(world, Wanted::new(words, Origin::User)).await;
    }

    /// They said it, and it may take a while.
    fn begin(world: &World, words: &str) -> JoinHandle<()> {
        let wanted = Wanted::new(words, Origin::User);
        world.session.planning.start(wanted).unwrap().work
    }

    async fn point_and_say(world: &World, words: &str, x: f64, y: f64) {
        let pointer = Some(Point { x, y });
        ask(
            world,
            Wanted {
                pointer,
                ..Wanted::new(words, Origin::User)
            },
        )
        .await;
    }

    fn last_note(world: &World) -> Value {
        world.app.heard("task.updated").last().unwrap()["notes"][0].clone()
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn no_model_hears_of_it() {
        let world = world(json!({}));
        say(&world, "Scroll down.").await;
        assert_eq!(world.app.lines(), ["scroll 64 48 0 120"], "for apps that know no pages");
        assert_eq!(world.app.labels(), ["Working", "Listening"]);
        assert_eq!(world.app.values("task.updated", "state"), ["active", "done"]);
        assert_eq!(last_note(&world), "instant: scroll 64 48 down (ok)");
        assert!(world.app.heard("error").is_empty() && !world.place.floor.is_busy());
    }

    /// The app shows the notes of a task, and keeps them.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn no_note_says_what_was_typed() {
        let world = world(json!({}));
        say(&world, "Type hunter2").await;
        assert_eq!(world.app.lines(), ["type \"hunter2\""]);
        assert_eq!(last_note(&world), "instant: type [redacted]");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_is_there_is_gone_to_by_its_name_alone() {
        let world = world(json!({"mode": "drive"}));
        world
            .place
            .config
            .open
            .set(vec!["✳ Free-fall".into(), "Invoices – Notes".into()]);
        world.place.config.apps.set(vec!["Safari".into()]);
        let orders = [
            ("Vete a Freefall.", "tab \"Freefall\""),
            ("Go to Invoices.", "tab \"Invoices\""),
            ("Vete a Safari.", "open \"Safari\""),
        ];
        for (words, _) in orders {
            say(&world, words).await;
        }
        assert_eq!(world.app.lines(), orders.map(|(_, line)| line));
        assert!(world.app.heard("error").is_empty());
        // Whom they write to is in such a name.
        assert_eq!(last_note(&world), "instant: open \"Safari\" (ok)");
    }

    /// They saw the same windows as before, and thought that it cannot do it.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn who_goes_to_an_app_in_background_hears_why_they_do_not_see_it() {
        for (words, told) in [
            ("Go to Safari.", "turn Background off in the menu"),
            ("Vete a Safari.", "desactiva Background en el menú"),
        ] {
            let world = world(json!({"mode": "background", "platform": "macos"}));
            world.place.config.apps.set(vec!["Safari".into()]);
            world.app.stays_behind.set(true);
            say(&world, words).await;
            assert_eq!(world.app.lines(), ["open \"Safari\""]);
            let said = &world.app.values("say", "text");
            assert!(said.len() == 1 && said[0].contains(told), "{said:?}");
            assert!(world.app.heard("error").is_empty());
            // It was in front already.
            world.app.stays_behind.set(false);
            say(&world, words).await;
            assert_eq!(world.app.heard("say").len(), 1);
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn more_is_of_what_was_done_last_whoever_did_it() {
        for (did, more, line) in [
            ("scroll 10 20 0 -300\ndone \"up\"\n", "again", "scroll 64 48 0 -300"),
            ("press volumeup\ndone \"louder\"\n", "un poco más", "press volumeup"),
            (
                "press volumeup\nsay \"louder\"\ndone \"\"\n",
                "baja",
                "press volumedown+volumedown",
            ),
        ] {
            let (world, model) = World::planning(json!({}), [did]);
            say(&world, "do what I showed you").await;
            say(&world, more).await;
            assert_eq!(world.app.lines().last().unwrap(), line, "{more}");
            assert_eq!(model.sent.borrow().len(), 1, "{more}");
        }
        // Now it is about the click, and what that means is for the model.
        let lines = ["press volumeup\nclick 10 20\ndone \"done\"\n", "done \"done\"\n"];
        let (world, model) = World::planning(json!({}), lines);
        say(&world, "do what I showed you").await;
        say(&world, "again").await;
        assert_eq!(model.sent.borrow().len(), 2);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_was_shown_goes_when_they_say_so() {
        for mode in ["drive", "guide"] {
            let answers = ["answer \"It is Tuesday.\"\ndone \"\"\n"];
            let asked = json!({"mode": mode, "modes": ["drive", "guide"], "capabilities": ["draw"]});
            let (world, model) = World::planning(asked, answers);
            say(&world, "what day is it?").await;
            say(&world, "close it").await;
            assert_eq!(world.app.lines().last().unwrap(), "clear", "{mode}");
            assert_eq!(model.sent.borrow().len(), 1);
        }
        // Now "it" is the app.
        let lines = ["press cmd+l\nsay \"Here it is\"\ndone \"\"\n", "done \"\"\n"];
        let (world, model) = World::planning(json!({}), lines);
        say(&world, "go to the address").await;
        say(&world, "close it").await;
        assert_eq!(model.sent.borrow().len(), 2);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_shortcut_is_the_one_of_the_app_in_use() {
        for (asked, front, keys) in [
            (json!({}), "Google Chrome", "press cmd+t"),
            (json!({"target_app": "Safari"}), "Notes", "press cmd+t"),
        ] {
            let world = world(asked);
            let state = json!({"held": [], "pointer": {"x": 0, "y": 0}, "frontmost_app": front});
            let state = serde_json::from_value(state).unwrap();
            world.place.client.reported.update(0.0, state);
            say(&world, "new tab").await;
            assert_eq!(world.app.lines(), [keys], "{front}");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_click_lands_where_the_user_points() {
        let world = world(json!({}));
        let shown = |seq: u32| serde_json::from_value(json!({"seq": seq, "region": [1000, 0, 256, 192]})).unwrap();
        world.place.screen.describe(shown(1));
        point_and_say(&world, "click", 1100.0, 40.0).await;
        assert_eq!(world.app.lines(), ["click 50 20"]);
        // On another screen, or nobody knows where.
        world.place.screen.describe(shown(2));
        point_and_say(&world, "click", 10.0, 40.0).await;
        say(&world, "double click").await;
        assert_eq!(world.app.lines().len(), 1);
        assert_eq!(world.app.values("error", "code"), ["instant", "instant"]);
        assert!(world.app.values("error", "message")[0].starts_with("Point at what to click"));
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn says_why_nothing_happened() {
        for (mode, fails, why) in [
            ("dry-run", Some("open_not_found"), "no app or folder by that name"),
            (
                "guide",
                None,
                "Guide mode never acts; switch to Background or Drive to run it",
            ),
        ] {
            let world = world(json!({ "mode": mode }));
            world.app.fails.borrow_mut().extend(fails);
            say(&world, "open Nowhere").await;
            let message = format!("“open Nowhere” did not run: {why}");
            assert_eq!(world.app.heard("error"), [json!({"code": CODE, "message": message})]);
            assert_eq!(world.app.values("task.updated", "state"), ["active", "stopped"]);
            assert_eq!(last_note(&world), message);
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_name_that_nobody_has_is_for_the_model() {
        let internet = ("Abre internet.", "open \"internet\"", "open_not_found");
        let app = (
            "Abre Paint.",
            "open \"Paint\"",
            "open_not_found: but this computer has \"Paint 2026\"",
        );
        let tab = ("Tap de Audio.", "tab \"Audio\"", "no_tab: Mail: \"Audios\"");
        let names = [internet, app, tab].into_iter();
        for ((said, line, why), is_kept_running) in names.flat_map(|name| [(name, true), (name, false)]) {
            let turn_by_turn = ["open Safari\ndone \"there it is\"\n"];
            let (world, planner) = World::planning(json!({"mode": "drive"}), turn_by_turn);
            let at_once = ScriptedModel::new(["open \"Safari\"\nDONE there it is"]);
            world.services.kept.replace(is_kept_running.then(|| at_once.clone()));
            world.app.fails.borrow_mut().extend([why]);
            say(&world, said).await;
            assert_eq!(world.app.lines()[..2], [line, "open \"Safari\""]);
            let told = if is_kept_running {
                at_once.prompt(0)
            } else {
                planner.prompt(0)
            };
            assert_eq!(
                told.contains(&format!("{line} (error: {why})")),
                said != internet.0,
                "{told}"
            );
            assert_eq!(world.app.values("task.updated", "state"), ["active", "done"]);
            assert_eq!(last_note(&world), "there it is");
            assert!(world.app.heard("error").is_empty());
            // Another failure says nothing about the words.
            world.app.fails.borrow_mut().extend(["app_not_ready"]);
            say(&world, "Abre Safari.").await;
            assert_eq!(world.app.values("error", "code"), [CODE]);
            let asked = [at_once.turns(), planner.turns()];
            assert_eq!(asked, if is_kept_running { [1, 0] } else { [0, 1] });
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_text_goes_where_the_caret_is_and_else_a_model_finds_its_place() {
        let can_tell = json!({"mode": "drive", "capabilities": ["ax.focus"]});
        let cannot = json!({"mode": "drive"});
        let typed = &["type \"llego tarde\""][..];
        let placed = &["click 10 20", "type \"llego tarde\"", "done \"typed\""][..];
        let mut page = named("AXWebArea", "message body");
        page["takes_text"] = json!(true);
        for (asked, focused, lines) in [
            (&can_tell, Some(named("AXTextArea", "Note")), typed),
            (&can_tell, Some(named("AXButton", "Note")), placed),
            // A mail is written in a page.
            (&can_tell, Some(page), typed),
            // Nobody knows. The user turned to Freefall to say it.
            (&can_tell, None, typed),
            (&cannot, Some(named("AXButton", "Note")), typed),
        ] {
            let by_a_model = ScriptedModel::new(["click 10 20\ntype \"llego tarde\"\ndone \"typed\"\n"]);
            let world = World::with(asked.clone(), by_a_model, judged_by_words());
            world.app.focused.replace(focused.clone());
            world.app.clicked.replace(Some(named("AXTextArea", "Note")));
            say(&world, "Escribe llego tarde.").await;
            assert_eq!(world.app.lines(), lines, "{focused:?}");
            assert_eq!(world.app.values("task.updated", "state"), ["active", "done"]);
        }
        // Without a model nobody can look for it.
        let world = world(can_tell);
        world.app.focused.replace(Some(named("AXButton", "Send")));
        say(&world, "Escribe llego tarde.").await;
        assert!(world.app.lines().is_empty());
        assert!(
            world.app.values("error", "message")[0]
                .ends_with("did not run: click where the text goes, and say it again")
        );
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_text_is_sent_only_when_it_is_there() {
        for (fails, lines, note) in [
            (
                None,
                &["type \"llego tarde\"", "press return"][..],
                "instant: type [redacted]",
            ),
            (
                Some("app_not_ready"),
                &["type \"llego tarde\""],
                "“Escribe llego tarde y envíalo.” did not run: app not ready",
            ),
        ] {
            let asked = json!({"mode": "drive", "capabilities": ["ax.focus"]});
            let world = World::with(asked, ScriptedModel::new([""; 0]), judged_by_words());
            world.app.focused.replace(Some(named("AXTextArea", "Message")));
            world.app.says_yes.set(true);
            world.app.fails.borrow_mut().extend(fails);
            say(&world, "Escribe llego tarde y envíalo.").await;
            assert_eq!(world.app.lines(), lines);
            assert_eq!(last_note(&world), note);
        }
    }

    /// Nobody hears that it was sent. A Return on its own may begin a new line.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn who_has_a_text_sent_hears_when_it_was_not() {
        for (says, sends, note) in [
            (
                "Escribe llego tarde y envíalo.",
                json!([null, true]),
                "“Escribe llego tarde y envíalo.” did not run: the text is still in its field",
            ),
            (
                "Pulsa enter.",
                json!([null]),
                "instant: press return on \"Message\" (ok)",
            ),
            (
                "Envíalo.",
                json!([true]),
                "“Envíalo.” did not run: the text is still in its field",
            ),
        ] {
            let asked = json!({"mode": "drive", "capabilities": ["ax.focus"]});
            let world = World::with(asked, ScriptedModel::new([""; 0]), judged_by_words());
            world.app.focused.replace(Some(named("AXTextArea", "Message")));
            world.app.stays_unsent.set(true);
            let wrote = Last::of(&line("type \"llego tarde\""), world.place.clock.now());
            world.place.client.last.replace(wrote);
            say(&world, says).await;
            let told: Vec<Value> = world
                .app
                .heard("computer.commands")
                .iter()
                .map(|data| data["cmds"][0]["sends"].clone())
                .collect();
            assert_eq!(json!(told), sends, "{says}");
            assert_eq!(last_note(&world), note);
        }
    }

    /// Claude Code keeps it while it answers, and no key hurries that while it
    /// compacts.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn who_has_a_text_sent_hears_that_it_waits_in_a_queue() {
        let waits = |unread| [Tongue::Spanish, Tongue::English].map(|tongue| told_unread(unread, tongue));
        let [queued, busy] = waits(Unread::Queued);
        let [compacting, _] = waits(Unread::Compacting);
        for (says, unread, refused, told) in [
            ("Envíalo.", Some(Unread::Queued), None, Some(queued)),
            ("Send it.", Some(Unread::Queued), None, Some(busy)),
            ("Y envía.", Some(Unread::Compacting), None, Some(compacting)),
            ("Y envía.", None, Some("compacting"), Some(compacting)),
            (
                "Escribe llego tarde y envíalo.",
                Some(Unread::Queued),
                None,
                Some(queued),
            ),
            ("Envíalo.", None, None, None),
        ] {
            let asked = json!({"mode": "drive", "capabilities": ["ax.focus"]});
            let world = World::with(asked, ScriptedModel::new([""; 0]), judged_by_words());
            world.app.focused.replace(Some(named("AXTextArea", "Message")));
            world.app.unread.set(unread);
            world.app.fails.borrow_mut().extend(refused);
            let wrote = Last::of(&line("type \"llego tarde\""), world.place.clock.now());
            world.place.client.last.replace(wrote);
            say(&world, says).await;
            let said: Vec<&str> = told.into_iter().collect();
            assert_eq!(world.app.values("say", "text"), said, "{says}");
            assert!(world.app.heard("error").is_empty(), "{says}");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn send_it_needs_no_model_where_return_sends() {
        for (field, sent) in [("Message", "press return"), ("Description", "press cmd+return")] {
            let asked = json!({"mode": "drive", "capabilities": ["ax.focus"]});
            let by_a_model = ScriptedModel::new(["press cmd+return\ndone \"sent\"\n"]);
            let world = World::with(asked, by_a_model, judged_by_words());
            world.app.focused.replace(Some(named("AXTextArea", field)));
            say(&world, "Escribe llego tarde.").await;
            say(&world, "Envíalo.").await;
            assert_eq!(world.app.lines()[..2], ["type \"llego tarde\"", sent], "{field}");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_safety_gate_asks_the_user_when_the_words_are_not_theirs() {
        let world = world(json!({"mode": "background", "target_app": "Notes"}));
        world.services.decider.score.set(4.0);
        say(&world, "press enter").await;
        assert_eq!(world.app.lines(), ["press return"]);
        assert!(world.app.heard("confirm.request").is_empty());
        let started = world.session.planning.start(Wanted::new("press enter", Origin::Model));
        sleep(Duration::from_secs(1)).await;
        let question = &world.app.heard("confirm.request")[0];
        let no = json!({"confirm_id": question["confirm_id"], "approved": false});
        world.say("confirm.reply", no).await;
        started.unwrap().work.await.unwrap();
        sleep(Duration::from_millis(1)).await;
        assert_eq!(world.app.lines().len(), 1);
        let message = &world.app.values("error", "message")[0];
        assert!(message.ends_with("blocked by the safety gate"), "{message}");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn waits_for_a_screen_that_nobody_hides() {
        let world = world(json!({}));
        world.place.screen.held(Some("a password field".into())).unwrap();
        say(&world, "scroll down").await;
        world.place.screen.held(None).unwrap();
        world.place.screen.hold.stopped(9999.0);
        say(&world, "scroll down").await;
        assert_eq!(
            world.app.values("error", "message"),
            [
                "Nothing was done: the app stopped sending the screen (a password field).",
                LATE,
            ]
        );
        assert!(world.app.lines().is_empty());
    }

    /// A session in which what is typed goes past the gate by its words alone,
    /// with an app that says what has the keys.
    fn writing(focused: Option<Value>, model: Rc<ScriptedModel>) -> World {
        let asked = json!({"mode": "drive", "capabilities": ["ax.focus", "draw"]});
        let world = World::with(asked, model, judged_by_words());
        world.app.focused.replace(focused);
        world
    }

    fn nobody() -> Rc<ScriptedModel> {
        ScriptedModel::new([""; 0])
    }

    const HIDDEN: &str = "what has the keys could not be checked";

    fn hide(world: &World) {
        world.place.screen.held(Some(HIDDEN.into())).unwrap();
    }

    fn show(world: &World) {
        world.place.screen.held(None).unwrap();
        world.app.show_screen();
    }

    /// The Mac was so busy that the app could not check what has the keys in
    /// time, and what the user dictated was gone.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn nobody_has_to_see_the_screen_to_type_where_the_caret_is() {
        for is_stopped in [true, false] {
            let world = writing(Some(named("AXTextArea", "Message")), nobody());
            match is_stopped {
                true => world.place.screen.hold.stopped(9999.0),
                false => hide(&world),
            }
            let began = tokio::time::Instant::now();
            say(&world, "Escribe llego tarde.").await;
            assert_eq!(world.app.lines(), ["type \"llego tarde\""]);
            assert!(began.elapsed() < Duration::from_millis(100), "{:?}", began.elapsed());
            assert!(world.app.heard("error").is_empty());
        }
        let world = world(json!({"mode": "drive"}));
        hide(&world);
        for (words, line) in [("open Notes", "open \"Notes\""), ("next song", "press nexttrack")] {
            say(&world, words).await;
            assert_eq!(world.app.lines().last().unwrap(), line);
        }
        say(&world, "scroll down").await;
        assert_eq!(world.app.lines().len(), 2, "nobody sees what it does");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_text_waits_for_an_app_that_is_slow_to_say_what_has_the_keys() {
        let by_a_model = ScriptedModel::new(["click 10 20\ntype \"llego tarde\"\ndone \"typed\"\n"]);
        let world = writing(Some(named("AXButton", "Send")), by_a_model.clone());
        world.app.tells_in.set(Duration::from_millis(1900));
        say(&world, "Escribe llego tarde.").await;
        assert_eq!(by_a_model.turns(), 1, "it is no text, and that was heard");
        world.app.focused.replace(Some(named("AXTextArea", "Message")));
        say(&world, "Escribe ya voy.").await;
        assert_eq!(world.app.lines().last().unwrap(), "type \"ya voy\"");
        assert_eq!(by_a_model.turns(), 1);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_text_that_needs_the_screen_waits_until_it_is_back() {
        let unknown = || writing(None, nobody());
        let secret = || {
            let world = writing(Some(named("AXSecureTextField", "Password")), nobody());
            world.app.says_yes.set(true);
            world
        };
        for world in [unknown(), secret()] {
            hide(&world);
            let typed = begin(&world, "Escribe llego tarde.");
            sleep(Duration::from_secs(12)).await;
            assert!(world.app.lines().is_empty() && world.app.heard("error").is_empty());
            show(&world);
            typed.await.unwrap();
            assert_eq!(world.app.lines(), ["type \"llego tarde\""]);
        }
        let world = World::unseen(json!({"mode": "drive", "capabilities": ["ax.focus"]}));
        world.app.focused.replace(Some(named("AXTextArea", "Message")));
        let typed = begin(&world, "Escribe llego tarde.");
        sleep(Duration::from_secs(12)).await;
        assert!(world.app.lines().is_empty(), "the app has just begun");
        world.app.show_screen();
        typed.await.unwrap();
        assert_eq!(world.app.lines(), ["type \"llego tarde\""]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_text_that_came_too_late_is_shown_to_whoever_said_it() {
        // They are somewhere else by now, and a model has to find the place.
        let by_a_model = ScriptedModel::new(["click 10 20\ntype \"llego tarde\"\ndone \"typed\"\n"]);
        let world = writing(None, by_a_model.clone());
        hide(&world);
        let typed = begin(&world, "Escribe llego tarde.");
        sleep(Duration::from_secs(3)).await;
        world.app.focused.replace(Some(named("AXTextArea", "Another message")));
        show(&world);
        typed.await.unwrap();
        assert_eq!(world.app.lines()[..2], ["answer \"llego tarde\"", "click 10 20"]);
        assert_eq!(world.app.values("say", "text")[0], WENT_ON);
        assert_eq!(by_a_model.turns(), 1);

        // The screen does not come back.
        let too_late = format!("Nothing was done: the app stopped sending the screen ({HIDDEN}).");
        let password = Some(named("AXSecureTextField", "Password"));
        for (focused, shown) in [(None, &["answer \"llego tarde\""][..]), (password, &[])] {
            let world = writing(focused, nobody());
            hide(&world);
            say(&world, "Escribe llego tarde.").await;
            assert_eq!(world.app.lines(), shown);
            assert_eq!(world.app.values("error", "message"), [too_late.as_str()]);
        }
        let world = World::unseen(json!({"mode": "drive", "capabilities": ["draw"]}));
        say(&world, "Escribe llego tarde.").await;
        assert_eq!(world.app.values("error", "message"), [LATE]);
        assert_eq!(world.app.lines(), ["answer \"llego tarde\""]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_text_that_an_app_did_not_take_is_shown_too() {
        let world = writing(Some(named("AXTextArea", "Message")), nobody());
        world.app.fails.borrow_mut().extend(["app_not_ready"]);
        say(&world, "Escribe llego tarde.").await;
        let shown = "answer \"llego tarde\"";
        assert_eq!(world.app.lines(), ["type \"llego tarde\"", shown]);
        // It is about what they were shown last.
        say(&world, "Close it.").await;
        assert_eq!(world.app.lines().last().unwrap(), "clear");
        // One that is there is not shown again when only its Return failed, nor
        // one that somebody said no to or stopped.
        let order = Instant::read("Escribe llego tarde y envíalo.", None, false, &world.place).unwrap();
        let ended = |how| Ended {
            line: String::new(),
            on: None,
            how,
            posted: None,
        };
        let ran = |hows: Vec<How>| Ok(hows.into_iter().map(ended).collect());
        let why = || "app_not_ready".to_owned();
        for ended in [
            ran(vec![How::Ran, How::Failed(why())]),
            ran(vec![How::Denied(why())]),
            ran(vec![How::Answered(why())]),
            ran(vec![]),
            Err(INTERRUPTED.into()),
        ] {
            let came = order.came(&world.place, ended).await;
            assert!(matches!(came, Ordered::Failed(_)), "{came:?}");
        }
        sleep(Duration::from_millis(1)).await;
        assert_eq!(world.app.lines().iter().filter(|line| **line == shown).count(), 1);
        // An app without cards says all of it, once.
        let long = "llego tarde ".repeat(9);
        for (text, end) in [
            (
                "llego tarde",
                "“Escribe llego tarde” did not run: app not ready".to_owned(),
            ),
            (long.trim(), format!("app not ready “{}”", long.trim())),
        ] {
            let world = World::with(json!({"mode": "drive"}), nobody(), judged_by_words());
            world.app.fails.borrow_mut().extend(["app_not_ready"]);
            say(&world, &format!("Escribe {text}")).await;
            assert_eq!(world.app.lines(), [format!("type \"{text}\"")]);
            let message = &world.app.values("error", "message")[0];
            assert!(message.ends_with(&end), "{message}");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_stop_ends_it_without_a_word() {
        for hidden in [true, false] {
            let world = world(json!({}));
            if hidden {
                world.place.screen.hold.stopped(9999.0);
            }
            world.app.takes.set(Duration::from_secs(60));
            let wanted = Wanted::new("scroll down", Origin::User);
            let started = world.session.planning.start(wanted).unwrap();
            sleep(Duration::from_secs(1)).await;
            world.place.floor.clear("the user stopped it").await;
            assert!(started.work.is_finished());
            assert_eq!(world.place.board.report(started.task).unwrap()["outcome"], "stopped");
            sleep(Duration::from_secs(60)).await;
            assert!(world.app.heard("error").is_empty());
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_model_that_was_named_gets_the_words() {
        let (world, model) = World::planning(json!({}), ["done \"done\"\n"]);
        let how = Way {
            model: Some("claude-code:other".into()),
            ..Way::default()
        };
        ask(
            &world,
            Wanted {
                how,
                ..Wanted::new("scroll down", Origin::Model)
            },
        )
        .await;
        assert_eq!(model.sent.borrow().len(), 1);
    }
}
