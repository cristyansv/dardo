//! Tasks whose words say what to do: "scroll down", "next tab", "open
//! example.com", "type hello". No model plans them. Their lines go past the
//! safety gate like any other.

use freefall_gate::takes_text;
use freefall_instant::{Intent, Situation, did_not_run, pixel_at, recognize};
use freefall_live::Ordered;
use freefall_planner::{Ended, How};
use freefall_protocol::Mode;
use freefall_protocol::brain::Point;

use super::workplace::Workplace;

/// Of an error the app shows as one about such a command.
pub const CODE: &str = "instant";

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
        let app = place.app();
        let situation = Situation {
            platform: place.terms.platform,
            app: app.as_deref(),
            now: place.clock.now(),
            last: place.client.last.borrow().clone(),
            overheard,
        };
        recognize(title, &situation).map(|intent| Instant {
            title: title.into(),
            intent,
            pointer,
            overheard,
        })
    }

    pub fn is_harmless(&self) -> bool {
        self.intent.is_harmless()
    }

    pub fn needs_an_app(&self) -> bool {
        self.intent.needs_an_app()
    }

    /// Its lines, for the screen as it is now. `None`: a text is dictated, and
    /// a model has to find where it goes. The error is for the user.
    pub async fn lines(&self, place: &Workplace) -> Result<Option<Vec<String>>, String> {
        if place.terms.mode() == Mode::Guide && self.intent != Intent::Clear {
            return Err(did_not_run(&self.title, "guide_mode"));
        }
        let screen = &place.screen;
        let ready = screen.fresh().await;
        let Some(frame) = screen.ring.newest().filter(|_| ready.is_ok()) else {
            return Err(match screen.hold.is_on() {
                true => {
                    let why = screen.hold.why();
                    format!("Nothing was done: the app stopped sending the screen ({why}).")
                }
                false => "No screen yet: Freefall needs Screen Recording to act.".into(),
            });
        };
        if matches!(self.intent, Intent::Type(_)) && !self.goes_into_a_text(place).await {
            return Ok(None);
        }
        let pointer = self.pointer.as_ref().and_then(|point| pixel_at(point, &frame));
        self.intent.lines(&frame, pointer).map(Some).map_err(|e| e.to_string())
    }

    /// Whether what is typed now lands in a text. When the app cannot tell,
    /// whoever turned to Freefall to say it knows where the caret is.
    async fn goes_into_a_text(&self, place: &Workplace) -> bool {
        let field = match place.terms.can("ax.focus") {
            true => place.client.focused(place.clock).await,
            false => None,
        };
        field.map_or(!self.overheard, |field| takes_text(&field))
    }

    /// No model could look for the place of the text.
    pub fn has_no_place(&self) -> String {
        did_not_run(&self.title, "click where the text goes, and say it again")
    }

    /// What came of it, by how its lines `ended`.
    pub fn came(&self, ended: Result<Vec<Ended>, String>) -> Ordered {
        let failed = |why: &str| Ordered::Failed(did_not_run(&self.title, why));
        let lines = match ended {
            Ok(lines) if lines.is_empty() => return failed("stopped"),
            Ok(lines) => lines,
            Err(why) => return failed(&why),
        };
        let refused = lines.iter().find_map(|line| match &line.how {
            How::Ran | How::WouldAsk => None,
            How::Denied(_) => Some(failed("blocked by the safety gate")),
            // "Abre internet": nobody has an app or a folder of that name.
            How::Failed(why) if why.starts_with("open_not_found") => {
                Some(Ordered::Unknown(did_not_run(&self.title, why)))
            }
            How::Skipped(why) | How::Failed(why) => Some(failed(why)),
        });
        refused.unwrap_or_else(|| {
            let ran: Vec<String> = lines.iter().map(ToString::to_string).collect();
            Ordered::Done(ran.join(", "))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_kernel::Config;
    use freefall_kernel::testing::ScriptedModel;
    use freefall_protocol::Origin;
    use serde_json::{Value, json};
    use tokio::time::sleep;

    use super::*;
    use crate::session::planning::{How as Way, Wanted};
    use crate::session::testing::{World, judged_by_words, named};

    /// A session whose model must not be asked: it has no key.
    fn world(asked: Value) -> World {
        let config = Config {
            provider: "openai:x".into(),
            ..Config::default()
        };
        World::with(asked, ScriptedModel::new([""; 0]), config)
    }

    async fn ask(world: &World, wanted: Wanted) {
        world.session.planning.start(wanted).unwrap().work.await.unwrap();
        // Let the app read the last of it.
        sleep(Duration::from_millis(1)).await;
    }

    async fn say(world: &World, words: &str) {
        ask(world, Wanted::new(words, Origin::User)).await;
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
        for is_kept_running in [true, false] {
            let turn_by_turn = ["open Safari\ndone \"there it is\"\n"];
            let (world, planner) = World::planning(json!({"mode": "drive"}), turn_by_turn);
            let at_once = ScriptedModel::new(["open \"Safari\"\nDONE there it is"]);
            world.services.kept.replace(is_kept_running.then(|| at_once.clone()));
            world.app.fails.borrow_mut().extend(["open_not_found"]);
            say(&world, "Abre internet.").await;
            assert_eq!(world.app.lines()[..2], ["open \"internet\"", "open \"Safari\""]);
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
                "“Escribe llego tarde y envíalo.” did not run: app_not_ready",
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
                "No screen yet: Freefall needs Screen Recording to act.",
            ]
        );
        assert!(world.app.lines().is_empty());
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
