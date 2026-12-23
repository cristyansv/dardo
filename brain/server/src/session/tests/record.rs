//! What the record says of an order that is typed, or said with the keys held.

use std::fs;

use freefall_data::Entry;

use super::*;
use crate::session::testing::came;

impl World {
    /// Of a user who wants a record.
    fn recorded(self) -> World {
        self.services.record.keep(true);
        self
    }

    /// What they said, each time, how it came and how it ended.
    fn told(&self) -> Vec<(String, By, End)> {
        let told = |order: Entry| (order.said, order.by, order.ended);
        self.orders().into_iter().map(told).collect()
    }
}

fn typed(said: &str, ended: End) -> (String, By, End) {
    (said.into(), By::Typed, ended)
}

fn nack(scope: &str) -> Value {
    json!({"scope": scope, "cmd_ids": [], "released": []})
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn an_order_is_there_once_it_is_over() {
    let slow = Reply {
        before_first: Duration::from_millis(700),
        ..Reply::from("press tab\ndone \"did it\"\n")
    };
    let world = World::new(json!({"mode": "drive"}), ScriptedModel::new(["done\n".into(), slow]));
    let mail = json!({"held": [], "pointer": {"x": 0, "y": 0}, "frontmost_app": "Mail"});
    world.say("client.state", mail).await;
    world.types("too early", false).await;
    assert!(world.orders().is_empty(), "nobody wanted that");
    world.say("record.set", json!({"on": true})).await;
    world.types("check the box", false).await;
    let order = world.orders().remove(0);
    assert_eq!(world.told(), [typed("check the box", End::Done)]);
    assert_eq!(order.app.as_deref(), Some("Mail"));
    assert_eq!(came(&order), ["press tab: ok", "done (6 letters): ok"]);
    assert_eq!(
        (order.ms.words, order.ms.request, order.ms.letters),
        (None, Some(0), Some(700))
    );
    world.say("record.set", json!({"on": false})).await;
    assert!(!world.services.record.path().exists());
}

/// Whether they want a record or not. Then nothing of it is on the disk.
#[tokio::test(flavor = "local", start_paused = true)]
async fn an_app_that_shows_the_orders_hears_of_each_one_when_it_is_over() {
    for (can, hears) in [("orders", 2), ("tokens", 0)] {
        let terms = json!({"mode": "drive", "capabilities": [can]});
        let replies = ["press tab\ntype \"hunter2\"\ndone \"did it\"\n".into(), endless()];
        let world = World::new(terms, ScriptedModel::new(replies));
        world.types("check the box", false).await;
        world.types("tidy up", false).await;
        assert_eq!(world.app.heard("order.ended").len(), hears / 2, "the other goes on");
        world.say("computer.input.nack", nack("escape")).await;
        sleep(Duration::from_secs(1)).await;
        let told = world.app.heard("order.ended");
        assert_eq!(told.len(), hears);
        for (order, (said, ended)) in told
            .iter()
            .zip([("check the box", "done"), ("tidy up", "stopped by Esc")])
        {
            assert_eq!((&order["said"], &order["ended"]), (&json!(said), &json!(ended)));
        }
        let lines = told.first().map(|order| order["did"].as_array().unwrap().iter());
        let lines: Vec<_> = lines.into_iter().flatten().map(|did| did["line"].clone()).collect();
        assert_eq!(
            lines,
            ["press tab", "type (7 letters)", "done (6 letters)"][..3 * (hears / 2)]
        );
        assert!(!world.services.record.path().exists());
    }
}

/// It would keep what the user says, for who knows whom.
#[tokio::test(flavor = "local", start_paused = true)]
async fn only_the_app_of_this_program_turns_it_on() {
    let world = World::from_outside(json!({}), Config::default());
    world.say("record.set", json!({"on": true})).await;
    assert!(!world.services.record.is_on());
    assert_eq!(world.app.heard("error").len(), 1);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_says_how_they_stopped_it() {
    for (kind, data, how) in [
        ("computer.input.nack", nack("escape"), End::ByEsc),
        ("computer.input.nack", nack("user-input"), End::ByHand),
        ("computer.input.nack", nack("permission"), End::Stopped),
        ("client.state", state(Some(false)), End::Stopped),
        ("input.text.append", json!({"text": "stop"}), End::ByHand),
        (
            "input.text.append",
            json!({"text": "Stop.", "spoken": true}),
            End::ByVoice,
        ),
    ] {
        let world = busy(json!({"mode": "drive"})).recorded();
        world.types("tidy up", false).await;
        world.say(kind, data.clone()).await;
        sleep(Duration::from_secs(1)).await;
        assert_eq!(world.told(), [typed("tidy up", how)], "{data}");
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_a_cancel_did_beside_the_stop_is_there_too() {
    for (spoken, by, how) in [(false, By::Typed, End::ByHand), (true, By::Voice, End::ByVoice)] {
        let world = busy(cancelling("drive")).recorded();
        world.app.fails.borrow_mut().push_back("nothing_to_cancel");
        world.types("tidy up", false).await;
        world.types("cancela", spoken).await;
        sleep(Duration::from_secs(1)).await;
        assert_eq!(world.told(), [typed("tidy up", how), ("cancela".into(), by, End::Done)]);
        assert_eq!(came(&world.orders()[1]), ["cancel: error: nothing_to_cancel"]);
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_made_room_for_an_order_goes_on_as_one_of_its_own() {
    let (world, _) = announcing("drive", [endless(), "press cmd+return\nDONE".into()]);
    let world = world.recorded();
    world.types("send Ana the report", false).await;
    world.types("next tab", false).await;
    world.say("computer.input.nack", nack("escape")).await;
    sleep(Duration::from_secs(1)).await;
    let expected = [
        typed("send Ana the report", End::WentOn),
        ("send Ana the report".into(), By::Again, End::ByEsc),
        // Until then the tab could still change something.
        typed("next tab", End::Done),
    ];
    assert_eq!(world.told(), expected);
}

/// The model of the last one hears of them, and does them all.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_nothing_was_done_for_is_in_the_words_of_the_next_one() {
    for (mode, does) in [("background", "press tab\ndone\n"), ("drive", "press tab\nDONE")] {
        let (world, _) = announcing(mode, [endless(), endless(), does.into()]);
        let world = world.recorded();
        for words in ["check the box", "and the one below it", "then save it"] {
            world.types(words, false).await;
        }
        sleep(Duration::from_secs(1)).await;
        let expected = [
            typed("check the box", End::WentOn),
            typed("check the box and the one below it", End::WentOn),
            typed("check the box and the one below it then save it", End::Done),
        ];
        assert_eq!(world.told(), expected, "{mode}");
    }
}

/// Whoever goes on with the last of them goes on with all.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_waited_for_something_else_has_the_words_of_all() {
    let (world, _) = announcing("drive", [endless(), endless(), "press tab\nDONE".into()]);
    let world = world.recorded();
    for words in ["check the box", "and the one below it", "next tab"] {
        world.types(words, false).await;
    }
    sleep(Duration::from_secs(1)).await;
    let again = ("check the box and the one below it".into(), By::Again, End::Done);
    let told = world.told();
    assert!(
        told.contains(&again) && told.contains(&typed("next tab", End::Done)),
        "{told:?}"
    );
}

/// What was done for it is under its own words, which can hold a password then.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_something_was_done_for_is_not_in_the_words_of_the_next_one() {
    let begins = Reply {
        deltas: vec!["press tab\n".into(), "press return\n".into()],
        between: Duration::from_secs(9999),
        ..Reply::default()
    };
    let (world, _) = announcing("background", [begins, "done\n".into()]);
    let world = world.recorded();
    world.types("check the box", false).await;
    world.types("then save it", false).await;
    sleep(Duration::from_secs(1)).await;
    assert_eq!(world.app.lines()[..1], ["press tab"]);
    let mut told = world.told();
    told.sort_by_key(|(said, ..)| said.clone());
    let expected = [typed("check the box", End::WentOn), typed("then save it", End::Done)];
    assert_eq!(told, expected);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_task_from_the_list_and_an_old_one_are_done_again() {
    let model = ScriptedModel::new(["done\n".into(), endless(), "done\n".into(), "done\n".into()]);
    let world = World::new(json!({"mode": "background"}), model).recorded();
    world.types("first", false).await;
    let first = world.task();
    world.types("second", false).await;
    world.say("task.activate", json!({"task_id": first})).await;
    world.app.show_screen();
    sleep(Duration::from_secs(1)).await;
    world
        .say("input.text.append", json!({"text": "third", "replay": true}))
        .await;
    sleep(Duration::from_secs(1)).await;
    let expected = [
        typed("first", End::Done),
        typed("second", End::ByHand),
        ("first".into(), By::Again, End::Done),
        ("third".into(), By::Again, End::Done),
    ];
    assert_eq!(world.told(), expected);
}

/// The app shows what a task would do, and does nothing.
#[tokio::test(flavor = "local", start_paused = true)]
async fn a_rehearsal_is_no_order() {
    let (world, _) = World::planning(json!({"mode": "dry-run"}), ["press tab\ndone\n"]);
    let world = world.recorded();
    world
        .say("input.text.append", json!({"text": "tidy up", "replay": true}))
        .await;
    sleep(Duration::from_secs(1)).await;
    assert_eq!((world.app.lines().len(), world.orders().len()), (2, 0));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_they_say_with_the_keys_held_is_there_also_when_nobody_could_read_it() {
    let world = World::new(json!({}), ScriptedModel::new(["done\n"])).recorded();
    let speech = &world.services.speech;
    let said = [
        Ok("tidy up".into()),
        Ok("[BLANK_AUDIO]".into()),
        Err(SpeechError::Status(503)),
    ];
    speech.texts.borrow_mut().extend(said);
    speech.delay.set(Duration::from_millis(300));
    for _ in 0..3 {
        world.session.take(&voice());
        world.say("input.audio.end", json!({})).await;
        sleep(Duration::from_secs(1)).await;
    }
    let expected = [("tidy up", End::Done), ("", End::Failed), ("", End::Failed)];
    let expected = expected.map(|(said, ended)| (said.into(), By::Voice, ended));
    assert_eq!(world.told(), expected);
    let orders = world.orders();
    assert_eq!((orders[0].ms.words, orders[0].ms.request), (Some(300), Some(300)));
    let whys: Vec<_> = orders.iter().filter_map(|order| order.why.as_deref()).collect();
    assert_eq!(whys, ["No speech heard", "Transcription failed (HTTP 503)."]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn an_order_that_could_not_begin_says_why() {
    let config = Config {
        provider: "openai:gpt".into(),
        ..Config::default()
    };
    let world = World::with(json!({}), ScriptedModel::new([""; 0]), config).recorded();
    world.types("tidy up", false).await;
    assert_eq!(world.told(), [typed("tidy up", End::Failed)]);
    let why = world.orders().remove(0).why.unwrap();
    assert_eq!(world.app.values("error", "message"), [why]);
}

/// So long they were asked, and nobody was slow.
/// The list of the tasks has only the sentence.
#[tokio::test(flavor = "local", start_paused = true)]
async fn a_task_that_the_model_gave_up_says_what_it_tried() {
    let world = World::planning(json!({"mode": "drive"}), [""; 0]).0.recorded();
    let failed = "failed \"It is gone.\" \"Open it: no app\"";
    world.services.kept.replace(Some(ScriptedModel::new([failed])));
    world.types("copy the report", false).await;
    let order = world.orders().remove(0);
    assert_eq!(
        (order.ended, order.why.as_deref()),
        (End::Failed, Some("It is gone. Tried: Open it: no app"))
    );
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_says_how_long_a_line_waited_for_a_yes() {
    let reply = "press cmd+q\ndone \"tidy\"\n";
    let world = World::with(
        json!({"mode": "background"}),
        ScriptedModel::new([reply]),
        judged_by_words(),
    );
    let world = world.recorded();
    world.types("tidy up", false).await;
    sleep(Duration::from_secs(3)).await;
    world.types("yes", false).await;
    assert_eq!(world.told(), [typed("tidy up", End::Done)]);
    let ms = world.orders()[0].ms;
    let without = ms.action.unwrap() - ms.waited.unwrap();
    assert!(ms.waited.unwrap() > 3900 && (0..100).contains(&without), "{ms:?}");
}

/// They may have said it with the rest: "log me in, it is ...".
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_they_said_is_only_counted_when_a_password_was_typed_for_it() {
    for at_once in [false, true] {
        for (role, is_kept) in [("AXSecureTextField", false), ("AXTextField", true)] {
            let lines = "click 10 10\ntype \"hunter2\"\n";
            let planned = ScriptedModel::new([&*format!("{lines}done \"hunter2 is in\"\n")]);
            let terms = json!({"mode": "drive", "capabilities": ["ax.at", "ax.focus"]});
            let world = World::with(terms, planned, judged_by_words()).recorded();
            if at_once {
                let kept = ScriptedModel::new([&*format!("{lines}DONE hunter2 is in.")]);
                world.services.kept.replace(Some(kept));
            }
            world.app.says_yes.set(true);
            let field = named(role, "Password");
            world.app.there.replace(Some(field.clone()));
            world.app.focused.replace(Some(field));
            world.types("log me in with hunter2", false).await;
            assert_eq!(world.app.lines()[1], "type \"hunter2\"");
            sleep(Duration::from_secs(1)).await;
            let text = fs::read_to_string(world.services.record.path()).unwrap();
            assert_eq!(text.contains("hunter2"), is_kept, "{text}");
            assert_eq!(text.contains("\"said\":\"(22 letters)\""), !is_kept, "{text}");
        }
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_another_program_wants_is_no_order_of_theirs() {
    let (world, _) = World::planning(json!({}), ["done\n"]);
    let world = world.recorded();
    for op in [
        json!({"op": "act", "lines": ["press tab"]}),
        json!({"op": "run_task", "text": "tidy up"}),
    ] {
        world.call(op).await.unwrap();
        sleep(Duration::from_secs(1)).await;
    }
    assert!(world.orders().is_empty());
}
