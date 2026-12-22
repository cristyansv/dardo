//! Tasks whose words say what to do: "scroll down", "next tab", "open
//! example.com". No model plans them. Their line goes past the safety gate
//! like any other.

use freefall_instant::{Intent, Situation, did_not_run, pixel_at, recognize};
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
            last: place.client.last.get(),
            overheard,
        };
        recognize(title, &situation).map(|intent| Instant {
            title: title.into(),
            intent,
            pointer,
        })
    }

    pub fn is_harmless(&self) -> bool {
        self.intent.is_harmless()
    }

    pub fn needs_an_app(&self) -> bool {
        self.intent.needs_an_app()
    }

    /// Its line, for the screen as it is now. The error is for the user.
    pub async fn line(&self, place: &Workplace) -> Result<String, String> {
        if place.terms.mode() == Mode::Guide {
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
        let pointer = self.pointer.as_ref().and_then(|point| pixel_at(point, &frame));
        self.intent.line(&frame, pointer).map_err(|e| e.to_string())
    }

    /// Nobody has an app or a folder of that name, so nothing happened and
    /// the words mean something else: "abre internet".
    pub fn missed(&self, ended: &Result<Vec<Ended>, String>) -> bool {
        let is_unknown = |line: &Ended| matches!(&line.how, How::Failed(why) if why.starts_with("open_not_found"));
        self.intent.may_miss() && ended.as_ref().is_ok_and(|lines| lines.last().is_some_and(is_unknown))
    }

    /// The line that ran, and how. The error is for the user.
    pub fn result(&self, ended: Result<Vec<Ended>, String>) -> Result<String, String> {
        let line = ended.and_then(|mut lines| lines.pop().ok_or("stopped".into()));
        let line = line.map_err(|why| did_not_run(&self.title, &why))?;
        match &line.how {
            How::Ran | How::WouldAsk => Ok(line.to_string()),
            How::Denied(_) => Err(did_not_run(&self.title, "blocked by the safety gate")),
            How::Skipped(why) | How::Failed(why) => Err(did_not_run(&self.title, why)),
        }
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
    use crate::session::testing::World;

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
        assert_eq!(world.app.lines(), ["scroll 64 48 0 360"]);
        assert_eq!(world.app.labels(), ["Working", "Listening"]);
        assert_eq!(world.app.values("task.updated", "state"), ["active", "done"]);
        assert_eq!(last_note(&world), "instant: scroll 64 48 0 360 (ok)");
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
    async fn the_safety_gate_still_asks_the_user() {
        let world = world(json!({"mode": "background", "target_app": "Notes"}));
        world.services.decider.score.set(4.0);
        let started = world.session.planning.start(Wanted::new("press enter", Origin::User));
        sleep(Duration::from_secs(1)).await;
        let question = &world.app.heard("confirm.request")[0];
        let no = json!({"confirm_id": question["confirm_id"], "approved": false});
        world.say("confirm.reply", no).await;
        started.unwrap().work.await.unwrap();
        sleep(Duration::from_millis(1)).await;
        assert!(world.app.lines().is_empty());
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
