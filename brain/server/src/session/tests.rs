use std::time::Duration;

use freefall_kernel::testing::{Reply, ScriptedModel};
use freefall_kernel::{Config, SpeechError};
use freefall_protocol::brain::Unread;
use freefall_protocol::media;
use futures_util::FutureExt;
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use super::testing::{World, judged_by_words, named};
use super::*;

mod record;

const ACTIVE: &str = "active";
const STOPPED: &str = "stopped";

/// Of a model that never gets there.
fn endless() -> Reply {
    Reply {
        before_first: Duration::from_secs(9999),
        ..Reply::from("done\n")
    }
}

/// A session whose first task never ends by itself.
fn busy(asked: Value) -> World {
    World::new(asked, ScriptedModel::new([endless(), "done\n".into(), "done\n".into()]))
}

fn state(consent: Option<bool>) -> Value {
    json!({"held": [], "pointer": {"x": 0, "y": 0}, "drive_consent": consent})
}

/// A second of it, as the microphone sends it.
fn voice() -> Vec<u8> {
    let wave = |i: u32| ((f64::from(i) * 0.05).sin() * 6000.0) as i16;
    let sound: Vec<u8> = (0..24_000).flat_map(|i| wave(i).to_le_bytes()).collect();
    media::encode(MediaKind::AudioIn, 1.0, 1, &sound)
}

impl World {
    fn states(&self) -> Vec<String> {
        self.app.values("task.updated", "state")
    }

    fn task(&self) -> u64 {
        self.app.heard("task.updated").last().unwrap()["task_id"]
            .as_u64()
            .unwrap()
    }

    async fn call(&self, call: Value) -> Result<Value, String> {
        self.session.call(serde_json::from_value(call).unwrap()).await
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_user_types_a_task_and_repeats_one() {
    let (world, _) = World::planning(json!({}), ["done\n", "done\n"]);
    world.say("input.text.append", json!({"text": "tidy up"})).await;
    sleep(Duration::from_secs(1)).await;
    world
        .say("input.text.append", json!({"text": "tidy up", "replay": true}))
        .await;
    sleep(Duration::from_secs(1)).await;
    let origins = world.app.values("task.updated", "origin");
    assert_eq!(origins, ["user", "user", "model", "model"]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_stop_ends_what_works_and_the_next_thing_waits_for_it() {
    let world = busy(json!({}));
    world.say("input.text.append", json!({"text": "wait"})).await;
    let nack = |scope: &str| json!({"scope": scope, "cmd_ids": [], "released": []});
    world
        .session
        .read(&json!({"type": "computer.input.nack", "ts": 1.0, "data": nack("user-input")}).to_string());
    world.say("input.text.append", json!({"text": "next"})).await;
    // What the screen showed before the stop no longer counts.
    world.app.show_screen();
    sleep(Duration::from_secs(1)).await;
    assert_eq!(world.states(), [ACTIVE, STOPPED, ACTIVE, "done"]);
    assert_eq!(world.app.labels()[..3], ["Thinking", "Paused", "Thinking"]);
    assert!(world.app.heard("error").is_empty());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn live_goes_on_after_a_stop() {
    let world = World::with(
        json!({}),
        ScriptedModel::new([""; 0]),
        Config {
            live_provider: "claude-code:m".into(),
            ..Config::default()
        },
    );
    world.say("live.start", json!({})).await;
    for (scope, stops) in [("user-input", 1), ("escape", 2)] {
        let nack = json!({"scope": scope, "cmd_ids": [], "released": []});
        world.say("computer.input.nack", nack).await;
        assert_eq!(world.services.call.stops.get(), stops);
    }
    assert!(
        world.app.labels().iter().all(|label| label != "Paused"),
        "nothing was at work"
    );
    let states = || world.app.heard("live.state").len();
    assert_eq!(states(), 1);
    world.say("live.stop", json!({})).await;
    assert_eq!((states(), world.services.call.ended.get()), (2, 1));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_microphone_is_lives_while_it_is_on() {
    let world = World::with(
        json!({}),
        ScriptedModel::new([""; 0]),
        Config {
            live_provider: "claude-code:m".into(),
            ..Config::default()
        },
    );
    let sound = |samples: usize| media::encode(MediaKind::AudioIn, 1.0, 1, &vec![0; 2 * samples]);
    world.session.take(&sound(100));
    world.say("live.start", json!({})).await;
    world.session.take(&sound(200));
    world.say("live.stop", json!({})).await;
    assert_eq!(*world.services.call.heard.borrow(), [200]);
    let nothing_is_left = async |times: usize| {
        world.say("input.audio.end", json!({})).await;
        assert_eq!(world.app.values("error", "code"), vec!["audio_empty"; times]);
    };
    nothing_is_left(1).await;
    // They only tapped the keys.
    world.session.take(&sound(300));
    world.say("live.stop", json!({})).await;
    nothing_is_left(2).await;
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_the_user_says_is_a_task_a_stop_or_nothing() {
    let world = busy(json!({}));
    let spoken = |text: &str| json!({"text": text, "spoken": true});
    world.say("input.text.append", spoken("[BLANK_AUDIO]")).await;
    assert_eq!(world.app.values("error", "message"), ["No speech heard"]);
    world.say("input.text.append", spoken("tidy up my notes")).await;
    assert_eq!(world.app.heard("task.updated")[0]["origin"], "user");
    world.say("input.text.append", spoken("Stop.")).await;
    assert_eq!(world.states(), [ACTIVE, STOPPED]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn an_answer_to_nothing_is_no_task_and_no_error_while_something_works() {
    for spoken in [false, true] {
        let world = busy(json!({}));
        for text in ["tidy up my notes", "Sí.", "No.", "No cierres nada.", "Gracias."] {
            let said = json!({"text": text, "spoken": spoken});
            world.say("input.text.append", said).await;
        }
        assert_eq!(world.states(), [ACTIVE]);
        assert!(world.app.heard("error").is_empty());
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_text_that_is_dictated_and_cannot_be_typed_is_not_lost() {
    for (asked, shown, told) in [
        (
            json!({"capabilities": ["draw"]}),
            &["answer \"llego tarde\""][..],
            "Speech recognized. Task did not start.",
        ),
        (json!({}), &[], "Speech recognized. Task did not start. “llego tarde”"),
    ] {
        let config = Config {
            decider: "acme".into(),
            ..Config::default()
        };
        let world = World::with(asked, ScriptedModel::new([""; 0]), config);
        let spoken = json!({"text": "Escribe llego tarde.", "spoken": true});
        world.say("input.text.append", spoken).await;
        sleep(Duration::from_millis(50)).await;
        assert_eq!(world.app.lines(), shown);
        assert_eq!(world.app.values("error", "message"), [told]);
        assert_eq!(world.states(), [""; 0]);
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_question_hears_a_yes_that_is_said_with_the_keys_held() {
    let lines = ScriptedModel::new(["click 10 10\ndone \"paid\"\n"]);
    let world = World::with(json!({"mode": "background"}), lines, judged_by_words());
    world.say("input.text.append", json!({"text": "pay the invoice"})).await;
    sleep(Duration::from_secs(1)).await;
    assert_eq!(world.app.heard("confirm.request").len(), 1);
    let spoken = |text: &str| json!({"text": text, "spoken": true});
    world.say("input.text.append", spoken("Sí, págala.")).await;
    sleep(Duration::from_secs(1)).await;
    assert_eq!(world.app.lines(), ["click 10 10", "done \"paid\""]);
    assert_eq!(world.states(), [ACTIVE, "done"]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_no_that_is_said_with_the_keys_held_is_heard_at_once() {
    let lines = ScriptedModel::new(["press cmd+q\n"]);
    let world = World::with(json!({"mode": "background"}), lines, judged_by_words());
    world
        .services
        .speech
        .texts
        .borrow_mut()
        .push_back(Ok("No, espera.".into()));
    world.say("input.text.append", json!({"text": "tidy up"})).await;
    sleep(Duration::from_secs(1)).await;
    assert_eq!(world.app.heard("confirm.request").len(), 1);
    world.session.take(&voice());
    world.say("input.audio.end", json!({})).await;
    sleep(Duration::from_secs(1)).await;
    assert_eq!(world.states(), ["active", "stopped"]);
    assert_eq!(
        world.app.values("error", "code"),
        ["stopped"],
        "and not that it is busy"
    );
    assert!(world.app.lines().is_empty());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_yes_with_the_keys_held_is_for_what_was_asked_when_they_began() {
    let lines = ScriptedModel::new(["press cmd+delete\npress cmd+q\ndone \"tidy\"\n"]);
    let world = World::with(json!({"mode": "background"}), lines, judged_by_words());
    let said = [Ok("yes".into()), Ok("yes".into())];
    world.services.speech.texts.borrow_mut().extend(said);
    world
        .say("input.text.append", json!({"text": "pay both invoices"}))
        .await;
    sleep(Duration::from_secs(1)).await;
    world.session.take(&voice());
    // They click on it, too, and the next line asks.
    let first = &world.app.values("confirm.request", "confirm_id")[0];
    world
        .say("confirm.reply", json!({"confirm_id": first, "approved": true}))
        .await;
    sleep(Duration::from_secs(1)).await;
    for (asked, lines) in [(2, 1), (2, 3)] {
        assert_eq!(world.app.heard("confirm.request").len(), asked);
        world.say("input.audio.end", json!({})).await;
        sleep(Duration::from_secs(1)).await;
        assert_eq!(world.app.lines().len(), lines);
        world.session.take(&voice());
    }
    assert!(world.app.heard("error").is_empty());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_spoken_click_lands_where_the_user_pointed() {
    let world = World::new(json!({}), ScriptedModel::new([""; 0]));
    let shown = |seq: u32| json!({"seq": seq, "region": [0, 0, 128, 96]});
    world.say("media.frame.meta", shown(1)).await;
    let heard = [Ok("Click.".into()), Err(SpeechError::Network)];
    world.services.speech.texts.borrow_mut().extend(heard);
    for pointer in [json!({"x": 30, "y": 40}), json!({"x": 50, "y": 60})] {
        world.session.take(&voice());
        world.say("input.audio.end", json!({ "pointer": pointer })).await;
        sleep(Duration::from_secs(1)).await;
    }
    assert_eq!(world.app.lines(), ["click 30 40"]);
    assert_eq!(world.app.heard("error")[0]["speech_fallback"], true);
    // The app recognizes by itself what the brain could not.
    world.say("media.frame.meta", shown(2)).await;
    world
        .say("input.text.append", json!({"text": "click", "spoken": true}))
        .await;
    sleep(Duration::from_secs(1)).await;
    assert_eq!(world.app.lines()[1..], ["click 50 60"]);
    // What they type comes from nowhere on the screen.
    world.say("media.frame.meta", shown(3)).await;
    world.say("input.text.append", json!({"text": "click"})).await;
    sleep(Duration::from_secs(1)).await;
    assert_eq!(world.app.lines().len(), 2);
    assert_eq!(world.app.values("error", "code"), ["audio", "instant"]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn whoever_starts_a_brain_can_record_what_it_hears() {
    let config = Config::default();
    let mut phrases = config.phrases.follow();
    let world = World::with(json!({}), ScriptedModel::new([""; 0]), config);
    world.services.speech.texts.borrow_mut().push_back(Ok("tierra".into()));
    world.session.take(&voice());
    world.say("input.audio.end", json!({})).await;
    sleep(Duration::from_secs(1)).await;
    let phrase = phrases.try_recv().unwrap();
    assert_eq!((phrase.words.unwrap().as_str(), phrase.sound.len()), ("tierra", 24_000));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_mouse_is_the_users_again_as_soon_as_they_take_it_back() {
    let world = busy(json!({"mode": "drive"}));
    world.say("client.state", state(None)).await;
    world.say("input.text.append", json!({"text": "wait"})).await;
    world.say("client.state", state(Some(true))).await;
    assert_eq!((world.place.terms.mode(), world.states().len()), (Mode::Drive, 1));
    world.say("client.state", state(Some(false))).await;
    assert_eq!(world.place.terms.mode(), Mode::DryRun);
    assert_eq!(world.states(), [ACTIVE, STOPPED]);
    let refused = world.call(json!({"op": "set_mode", "mode": "drive"})).await;
    assert_eq!(refused.unwrap_err(), "drive requires explicit app consent");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_user_manages_the_list() {
    let world = busy(json!({}));
    world.say("input.text.append", json!({"text": "wait"})).await;
    let task = json!({"task_id": world.task()});
    world.say("task.dismiss", task.clone()).await;
    assert_eq!(world.states(), [ACTIVE, STOPPED]);
    assert!(!world.place.floor.is_busy(), "closing a task that runs ends it");
    world
        .say("task.finish", json!({"task_id": world.task().to_string()}))
        .await;
    assert_eq!(world.states().last().unwrap(), "done");
    world.say("task.activate", task.clone()).await;
    world.app.show_screen();
    sleep(Duration::from_secs(1)).await;
    assert_eq!(world.states()[3..], [ACTIVE, "done"]);
    world.say("task.activate", json!({"task_id": 99})).await;
    assert_eq!(world.app.values("error", "message"), ["unknown task"]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn running_a_task_again_ends_the_one_that_runs() {
    let endless = Reply {
        before_first: Duration::from_secs(9999),
        ..Reply::from("done\n")
    };
    let world = World::new(
        json!({}),
        ScriptedModel::new(["done\n".into(), endless, "done\n".into()]),
    );
    world.say("input.text.append", json!({"text": "first"})).await;
    sleep(Duration::from_secs(1)).await;
    let first = world.task();
    world.say("input.text.append", json!({"text": "second"})).await;
    world.say("task.activate", json!({"task_id": first})).await;
    world.app.show_screen();
    sleep(Duration::from_secs(1)).await;
    let updates = world.app.heard("task.updated");
    let seen: Vec<_> = updates
        .iter()
        .map(|t| (t["title"].as_str().unwrap(), t["state"].as_str().unwrap()))
        .collect();
    assert_eq!(
        seen[2..],
        [
            ("second", ACTIVE),
            ("second", STOPPED),
            ("first", ACTIVE),
            ("first", "done")
        ]
    );
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn another_program_runs_lines_in_the_mode_it_picks() {
    let (world, _) = World::planning(json!({}), []);
    let mode = world.call(json!({"op": "set_mode", "mode": "guide"})).await;
    assert_eq!(mode, Ok(json!({"mode": "guide"})));
    let act = json!({"op": "act", "lines": ["point 10 20 \"here\"", "press tab"]});
    let ran = world.call(act).await.unwrap();
    assert_eq!(ran[0], "point 10 20 \"here\" (ok)");
    assert!(ran[1].as_str().unwrap().starts_with("press tab ("), "{ran}");
    assert_eq!(world.app.lines().len(), 1, "nothing is pressed in Guide");
    assert_eq!(world.app.labels().last().unwrap(), "Listening");
    let wrong = world.call(json!({"op": "act", "lines": ["dance"]})).await;
    assert!(wrong.unwrap_err().contains("not a command"));
}

/// Every app can paste a PNG.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_a_line_copies_reaches_the_app_as_a_png() {
    let (world, _) = World::planning(json!({"mode": "drive"}), []);
    let copy = json!({"op": "act", "lines": ["copy 20 30 64 48"]});
    world.call(copy).await.unwrap();
    let image = &world.app.heard("computer.commands")[0]["cmds"][0]["image"];
    assert_eq!((&image["width"], &image["height"]), (&json!(64), &json!(48)));
    assert!(image["png"].as_str().unwrap().starts_with("iVBORw0KGgo"), "{image}");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn another_program_waits_for_what_runs_and_may_stop_it() {
    let world = busy(json!({}));
    let started = world.call(json!({"op": "run_task", "text": "wait"})).await.unwrap();
    assert_eq!((&started["state"], &started["outcome"]), (&json!(ACTIVE), &Value::Null));
    for op in [
        json!({"op": "act", "lines": ["press tab"]}),
        json!({"op": "set_mode", "mode": "guide"}),
        json!({"op": "run_task", "text": "more"}),
    ] {
        assert_eq!(world.call(op).await.unwrap_err(), refusal::BUSY);
    }
    assert_eq!(world.call(json!({"op": "stop"})).await, Ok(json!({"stopped": true})));
    let status = json!({"op": "task_status", "id": started["task_id"]});
    assert_eq!(world.call(status).await.unwrap()["outcome"], STOPPED);
    let unknown = world
        .call(json!({"op": "task_status", "id": 1234567}))
        .await
        .unwrap_err();
    assert_eq!(unknown, "unknown task: not started in this app session");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn another_program_sends_the_screen_only_where_the_user_allows() {
    let (world, _) = World::planning(json!({}), []);
    for (key, spec) in [("provider", "openai:gpt"), ("decider", "gemini-decision:x")] {
        let refused = world
            .call(json!({"op": "run_task", "text": "look", key: spec}))
            .await
            .unwrap_err();
        assert!(refused.contains(&format!("{key} '{spec}' is not allowed")), "{refused}");
    }
    assert!(world.services.asked.borrow().is_empty());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn another_program_asks_about_the_screen() {
    let (world, _) = World::planning(json!({}), []);
    world.services.decider.probability.set(0.7);
    let ask = |question: Value| json!({"op": "decide", "questions": [question]});
    let question = json!({"name": "open", "kind": "predicate", "instructions": "Is it open?"});
    let answers = world.call(ask(question.clone())).await.unwrap();
    assert_eq!(
        (&answers[0]["name"], &answers[0]["probability"]),
        (&json!("open"), &json!(0.7))
    );
    sleep(Duration::from_millis(1)).await;
    assert_eq!(world.app.labels(), ["Thinking", "Listening"]);
    for (question, why) in [
        (
            json!({"name": "q", "kind": "choice", "instructions": "", "options": []}),
            "q: a choice needs options",
        ),
        (
            json!({"name": "q", "kind": "score", "instructions": "", "levels": 11}),
            "q: a score needs 2 to 10 levels",
        ),
    ] {
        assert_eq!(world.call(ask(question)).await.unwrap_err(), why);
    }
    world
        .say(
            "client.state",
            json!({"held": [], "pointer": {"x": 0, "y": 0}, "frames_held": "a password"}),
        )
        .await;
    for op in [
        ask(question),
        json!({"op": "observe"}),
        json!({"op": "act", "lines": ["press tab"]}),
    ] {
        assert!(world.call(op).await.unwrap_err().contains("a password"));
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_app_leaves() {
    let world = busy(json!({}));
    world.say("live.start", json!({})).await;
    world.say("input.text.append", json!({"text": "wait"})).await;
    world.session.close().await;
    assert!(!world.place.floor.is_busy());
    assert_eq!(world.services.call.ended.get(), 1);
}

/// The modes of an app that counts down, and what a model writes there: the
/// planner, and one that is kept running.
fn announcing<R: Into<Reply>>(mode: &str, replies: impl IntoIterator<Item = R>) -> (World, Rc<ScriptedModel>) {
    let terms = json!({"mode": mode, "confirmations": false, "capabilities": ["countdown", "cancel"]});
    let model = ScriptedModel::new(replies);
    let world = World::with(terms, model.clone(), judged_by_words());
    if mode == "drive" {
        world.services.kept.replace(Some(model.clone()));
    }
    (world, model)
}

impl World {
    async fn types(&self, text: &str, spoken: bool) {
        self.say("input.text.append", json!({"text": text, "spoken": spoken}))
            .await;
        sleep(Duration::from_secs(1)).await;
    }

    /// The line that waits for the user, and whether the app counts down.
    fn waits(&self) -> Option<(String, bool)> {
        self.place.client.question()?;
        let asked = self.app.heard("confirm.request").pop()?;
        Some((asked["summary"].as_str()?.into(), asked["by_itself"] == true))
    }
}

/// Typed or said with the keys held, it does not wait. Its model goes on with the
/// other one afterwards.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_they_ask_for_now_stops_what_is_at_work() {
    for spoken in [false, true] {
        let model = ScriptedModel::new([endless(), "done\n".into()]);
        let world = World::new(json!({}), model.clone());
        world.types("read all my mail", spoken).await;
        world.types("turn the wifi off", spoken).await;
        assert_eq!(world.states(), [ACTIVE, STOPPED, ACTIVE, "done"]);
        assert!(world.app.heard("error").is_empty());
        let stopped = &world.app.heard("task.updated")[1];
        assert_eq!(stopped["notes"], json!(["the user asked for something else"]));
        let told = model.prompt(1);
        assert!(told.contains("that was at work: \"read all my mail\"."), "{told}");
    }
}

/// Whatever it noted since.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_was_stopped_for_something_else_hears_that_when_it_goes_on() {
    let model = ScriptedModel::new([endless(), "done\n".into(), "done\n".into()]);
    let world = World::new(json!({}), model.clone());
    world.types("read all my mail", false).await;
    let task = world.task();
    world.types("turn the wifi off", false).await;
    world.place.board.note(task, "half of it is read");
    world.say("task.activate", json!({"task_id": task})).await;
    sleep(Duration::from_secs(1)).await;
    let told = model.prompt(2);
    assert!(told.contains("This was stopped in the middle"), "{told}");
}

/// The text is sent, and only what the program there made of it is not known yet.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_was_done_when_they_asked_for_the_next_is_not_done_again() {
    let terms = json!({"mode": "drive", "capabilities": ["ax.focus"]});
    let world = World::with(terms, ScriptedModel::new(["done\n"]), judged_by_words());
    world.app.focused.replace(Some(named("AXTextArea", "Message")));
    world.app.unread.set(Some(Unread::Sending));
    for words in ["Escribe llego tarde y envíalo.", "next tab"] {
        world.say("input.text.append", json!({"text": words})).await;
        sleep(Duration::from_millis(100)).await;
    }
    sleep(Duration::from_secs(9)).await;
    assert_eq!(world.app.lines()[1..], ["press return", "press control+tab"]);
    assert_eq!(world.states(), [ACTIVE, "done", ACTIVE, "done"]);
}

/// No model takes it up there, so it begins again. Part of it may be done, so what
/// they had asked for is no longer done without a word.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_an_order_stopped_goes_on_after_it() {
    let lines = "press cmd+return\nDONE";
    let (world, model) = announcing("drive", [endless(), lines.into()]);
    world.types("send Ana the report", false).await;
    world.types("next tab", false).await;
    assert_eq!(world.app.lines(), ["press control+tab"]);
    assert_eq!(world.states(), [ACTIVE, STOPPED, ACTIVE, "done", ACTIVE]);
    assert!(world.waits().is_some_and(|(_, by_itself)| by_itself));
    let told = model.prompt(1);
    assert!(told.contains("This was stopped in the middle"), "{told}");
    // Both end with a stop, also when whoever said it is gone before the app has let
    // go of the line.
    for stays in [true, false] {
        let (world, _) = announcing("drive", [endless(), lines.into()]);
        world.types("send Ana the report", false).await;
        world.app.takes.set(Duration::from_secs(9));
        world.types("next tab", false).await;
        if stays {
            world.types("stop", false).await;
        } else {
            assert!(world.place.halt("the user said stop").now_or_never().is_none());
        }
        sleep(Duration::from_secs(9)).await;
        assert_eq!(world.states(), [ACTIVE, STOPPED, ACTIVE, STOPPED], "{stays}");
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_another_program_wants_waits_for_a_yes() {
    for (op, asks) in [
        (json!({"op": "act", "lines": ["press cmd+w"]}), "Close the window?"),
        (json!({"op": "run_task", "text": "tidy up"}), "Quit this app?"),
    ] {
        let (world, _) = announcing("background", ["press cmd+q\n"]);
        // One waits for its lines, and the other does not.
        let _ = timeout(Duration::from_secs(1), world.call(op)).await;
        sleep(Duration::from_secs(1)).await;
        let asked = world.app.heard("confirm.request").pop().unwrap();
        assert_eq!((&asked["summary"], asked.get("by_itself")), (&json!(asks), None));
    }
}

/// A yes lets it go, a no ends it, and the model hears everything else. If it
/// writes the line again then, that one waits for a yes.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_they_say_while_it_counts_down_stops_it_and_is_heard() {
    for (mode, done) in [("background", "done"), ("drive", "DONE")] {
        for (text, spoken) in [
            ("espera, guarda antes", true),
            ("how much is it?", true),
            ("no, a Ana", false),
            ("mejor mañana", false),
        ] {
            let replies = [
                format!("press cmd+q\npress tab\n{done} \"tidy\"\n"),
                format!("press cmd+s\npress cmd+q\n{done} \"saved\"\n"),
            ];
            let (world, model) = announcing(mode, replies.iter().map(String::as_str));
            world.types("tidy up", false).await;
            assert_eq!(world.waits(), Some(("Quit this app".into(), true)));
            world.types(text, spoken).await;
            // The screen has to come to rest.
            sleep(Duration::from_secs(2)).await;
            assert!(model.prompt(1).contains(text), "{}", model.prompt(1));
            assert_eq!(world.app.lines(), ["press cmd+s"], "{text}");
            let (asked, goes) = world.waits().unwrap();
            assert!(asked.ends_with('?') && !goes, "{asked}");
            // Until they say so.
            world.types("vale", spoken).await;
            assert_eq!(world.app.lines()[1], "press cmd+q");
            assert_eq!(world.app.values("error", "message"), [""; 0]);
        }
        for (text, spoken) in [("cancela", true), ("cancela", false), ("no", false), ("stop", false)] {
            let replies = [
                format!("press cmd+q\npress tab\n{done}"),
                format!("{done} \"all right\""),
            ];
            let (world, _) = announcing(mode, replies.iter().map(String::as_str));
            world.types("tidy up", false).await;
            world.types(text, spoken).await;
            assert_eq!((world.waits(), world.app.lines()), (None, vec![]), "{text}");
            assert!(!world.place.floor.is_busy(), "{text}");
        }
    }
}

fn cancelling(mode: &str) -> Value {
    json!({"mode": mode, "capabilities": ["cancel"]})
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn who_says_cancel_may_mean_what_an_app_asks() {
    for mode in ["dry-run", "background", "drive"] {
        for (words, spoken, lines) in [
            ("Cancela.", true, &["cancel any"][..]),
            ("cancel that", false, &["cancel any"]),
            ("Para.", true, &[]),
            ("stop", false, &[]),
        ] {
            for error in [None, Some("nothing_to_cancel")] {
                let (world, model) = World::planning(cancelling(mode), [""; 0]);
                world.app.fails.borrow_mut().extend(error);
                world.types(words, spoken).await;
                assert_eq!(world.app.lines(), lines, "{mode}: {words}");
                for told in ["error", "say", "task.updated"] {
                    assert!(world.app.heard(told).is_empty(), "{told}: {words}");
                }
                assert!(!world.place.floor.is_busy() && model.turns() == 0);
            }
        }
    }
}

/// Then only what loses nothing goes with it.
#[tokio::test(flavor = "local", start_paused = true)]
async fn a_cancel_may_be_for_the_work_alone() {
    for spoken in [true, false] {
        let world = busy(cancelling("drive"));
        world.types("tidy up", false).await;
        world.app.fails.borrow_mut().push_back("nothing_to_cancel");
        world.types("cancela", spoken).await;
        assert_eq!(world.app.lines(), ["cancel"]);
        assert_eq!(world.app.labels().last().unwrap(), "Paused", "they see that it stopped");
        world.types("cancela", spoken).await;
        assert_eq!(world.app.lines()[1..], ["cancel any"]);
    }
    // They had begun to say it when that was still at work.
    let slow = Reply {
        before_first: Duration::from_millis(1500),
        ..Reply::from("done\n")
    };
    let world = World::new(cancelling("drive"), ScriptedModel::new([slow]));
    world
        .services
        .speech
        .texts
        .borrow_mut()
        .push_back(Ok("Cancela.".into()));
    world.types("tidy up", false).await;
    world.session.take(&voice());
    sleep(Duration::from_secs(1)).await;
    assert_eq!(world.states(), [ACTIVE, "done"]);
    world.session.take(&voice());
    world.say("input.audio.end", json!({})).await;
    sleep(Duration::from_secs(1)).await;
    assert_eq!(world.app.lines().last().unwrap(), "cancel");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_typed_cancel_may_be_for_live_alone() {
    let world = World::with(
        cancelling("drive"),
        ScriptedModel::new([""; 0]),
        live::testing::config(),
    );
    world.say("live.start", json!({})).await;
    for (is_at_work, line) in [(true, "cancel"), (false, "cancel any")] {
        world.services.call.at_work.set(is_at_work);
        world.types("cancel", false).await;
        assert_eq!(world.app.lines().last().unwrap(), line);
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_model_looks_at_what_stays_after_a_cancel() {
    for (mode, done) in [("background", "done"), ("drive", "DONE")] {
        let (world, model) = announcing(mode, [format!("press escape\n{done} \"it is gone\"\n").as_str()]);
        world.app.fails.borrow_mut().push_back("not_closed");
        world.types("Cancela.", true).await;
        sleep(Duration::from_secs(2)).await;
        assert_eq!(world.app.lines()[..2], ["cancel any", "press escape"], "{mode}");
        let told = model.prompt(0);
        let tried = "This was tried before you, and it did not work: cancel what an app asks in front of them (error: \
                     not_closed";
        assert!(told.contains("Cancela.") && told.contains(tried), "{told}");
        assert_eq!(world.states(), [ACTIVE, "done"]);
        assert!(world.app.heard("error").is_empty());
    }
    let nobody = Config {
        provider: "openai:x".into(),
        ..judged_by_words()
    };
    let world = World::with(cancelling("drive"), ScriptedModel::new([""; 0]), nobody);
    world.app.fails.borrow_mut().push_back("not_closed");
    world.types("cancel", false).await;
    assert_eq!(world.app.heard("error").len(), 1, "they hear that no model can look");
}

/// An app may take its time to put it away.
#[tokio::test(flavor = "local", start_paused = true)]
async fn nobody_waits_until_it_is_cancelled() {
    let (world, _) = World::planning(cancelling("background"), ["press tab\n", "done\n"]);
    world.app.takes.set(Duration::from_secs(3));
    world.types("cancela", false).await;
    assert!(world.place.floor.is_busy());
    let stop = json!({"scope": "escape", "cmd_ids": [], "released": []});
    world.say("computer.input.nack", stop).await;
    assert!(!world.place.floor.is_busy());
    world.types("cancela", false).await;
    world.types("tidy up", false).await;
    assert!(world.place.board.current().is_some());
    sleep(Duration::from_secs(20)).await;
    assert_eq!(world.app.lines()[..3], ["cancel any", "cancel any", "press tab"]);
    assert_eq!(world.app.values("error", "message"), [""; 0]);
}

/// They held the keys before the line was there: a yes is for something else,
/// and all the rest stops it.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_they_began_to_say_before_it_counts_down_is_no_yes_to_it() {
    for (says, stops) in [("Sí.", false), ("No.", true), ("Espera, guarda antes.", true)] {
        let slow = Reply {
            before_first: Duration::from_secs(2),
            ..Reply::from("press cmd+q\ndone \"tidy\"\n")
        };
        let (world, _) = announcing("background", [slow, "say \"All right.\"\ndone \"\"\n".into()]);
        world.services.speech.texts.borrow_mut().push_back(Ok(says.into()));
        world.types("tidy up", false).await;
        world.session.take(&voice());
        sleep(Duration::from_secs(2)).await;
        assert!(world.waits().is_some_and(|(_, goes)| goes), "it is announced");
        world.session.take(&voice());
        world.say("input.audio.end", json!({})).await;
        sleep(Duration::from_secs(1)).await;
        assert_eq!(world.waits().is_none(), stops, "{says}");
        assert!(!world.app.lines().contains(&"press cmd+q".into()), "{says}");
    }
}

/// It counts down again then, and only the brain knows when that is.
#[tokio::test(flavor = "local", start_paused = true)]
async fn the_app_hears_when_it_is_known_what_they_said_with_the_keys() {
    let world = busy(json!({}));
    let told = || {
        let heard = world.app.heard("live.activity");
        let ends = |it: &&Value| it["who"] == "user" && it["active"] == false;
        heard.iter().filter(ends).count()
    };
    let speech = &world.services.speech;
    let says = async |words: Result<String, SpeechError>| {
        speech.texts.borrow_mut().push_back(words);
        world.session.take(&voice());
        world.say("input.audio.end", json!({})).await;
        sleep(Duration::from_secs(1)).await;
    };
    says(Ok("open Notes".into())).await;
    assert_eq!(told(), 1);
    says(Ok(String::new())).await;
    assert_eq!(told(), 2, "only a noise");
    // Too short for the microphone.
    world.say("input.audio.end", json!({})).await;
    assert_eq!(told(), 3);
    // The app can try by itself.
    says(Err(SpeechError::Network)).await;
    assert_eq!(told(), 3);
    world.types("open Notes", true).await;
    assert_eq!(told(), 4);
    // It is written down still, and nobody waits for it any more.
    speech.delay.set(Duration::from_secs(2));
    says(Ok("open Notes".into())).await;
    assert_eq!(told(), 4);
    let nack = json!({"scope": "escape", "cmd_ids": [], "released": []});
    world.say("computer.input.nack", nack).await;
    assert_eq!(told(), 5);
}

/// The one who is at work hears what they do not want any more, also when they
/// say it to nobody.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_they_refuse_while_a_task_is_at_work_waits_for_a_yes() {
    for (says, spoken, goes) in [
        ("pero no cierres nada", true, false),
        ("no cierres nada", false, false),
        ("muchas gracias", true, true),
        (" ", false, true),
    ] {
        let slow = Reply {
            before_first: Duration::from_secs(2),
            ..Reply::from("press cmd+w\ndone \"tidy\"\n")
        };
        let (world, _) = announcing("background", [slow]);
        world.types("ordena esto", false).await;
        world.types(says, spoken).await;
        sleep(Duration::from_secs(1)).await;
        assert_eq!(world.waits().unwrap().1, goes, "{says}");
    }
}

/// It had moved by the end of the count, so the model writes it once more. Only
/// just that, and only at once.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_they_let_go_is_not_announced_again_when_its_place_had_changed() {
    let send = "click 10 10\n";
    for (fails, says, again, announced) in [
        (None, None, send, 1),
        // The app found another one there.
        (Some("stale_target"), None, send, 1),
        (None, Some("mira esto"), send, 2),
        (None, None, "click 12 10\n", 2),
        (None, None, "press cmd+w\n", 2),
        (None, None, "press tab\nclick 10 10\n", 2),
    ] {
        let terms = json!({"mode": "background", "confirmations": false, "capabilities": ["countdown", "ax.at"]});
        let again = Reply {
            before_first: Duration::from_secs(2),
            ..Reply::from(again)
        };
        let world = World::with(terms, ScriptedModel::new([send.into(), again]), judged_by_words());
        world.app.there.replace(Some(named("AXButton", "Send")));
        world.types("ordena esto", false).await;
        world.app.fails.borrow_mut().extend(fails);
        sleep(Duration::from_secs(2)).await;
        if fails.is_none() {
            let mut moved = named("AXButton", "Send");
            moved["x"] = json!(4);
            world.app.there.replace(Some(moved));
            world.app.show_screen();
        }
        let id = &world.app.values("confirm.request", "confirm_id")[0];
        let lets_go = json!({"confirm_id": id, "approved": true});
        world.say("confirm.reply", lets_go).await;
        sleep(Duration::from_secs(1)).await;
        if let Some(says) = says {
            world.session.planning.overhears(says);
        }
        sleep(Duration::from_secs(2)).await;
        let told = world.app.values("confirm.request", "summary");
        assert_eq!(told.len(), announced, "{told:?}: {:?}", world.app.lines());
    }
}

/// The app counts down, and is gone.
#[tokio::test(flavor = "local", start_paused = true)]
async fn nobody_stopped_what_nobody_answered() {
    let (world, _) = announcing("background", [""]);
    let act = json!({"op": "act", "lines": ["press cmd+q"]});
    let ran = world.call(act).await.unwrap();
    assert!(ran[0].as_str().unwrap().contains("nobody answered"), "{ran}");
}
