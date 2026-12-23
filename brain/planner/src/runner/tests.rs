use std::sync::Arc;
use std::time::Duration;

use freefall_gate::{AskedFor, Asks};
use freefall_kernel::job::unless;
use freefall_lines::Element;
use freefall_protocol::Mode;
use freefall_protocol::brain::{AxElement, AxElements};
use tokio::task::LocalSet;
use tokio::time::{Instant, sleep};

use super::*;
use crate::repeats::Repeat;
use crate::testing::{LINE_TAKES, World, element, frame_at, line, screen, settings};

async fn on(world: &World, lines: &[&str]) -> Vec<String> {
    LocalSet::new().run_until(world.act(lines)).await
}

fn in_mode(mode: Mode) -> World {
    World::new(Settings { mode, ..settings() })
}

/// A field, and a button that sends.
fn form(world: &World) {
    let row = |n, role: &str, title: &str, y, w| AxElement {
        n: Some(n),
        role: role.into(),
        title: Some(title.into()),
        y,
        w,
        h: 20,
        ..AxElement::default()
    };
    let table = AxElements {
        table: "t".into(),
        frame_seq: 1,
        frame: [1000, 800],
        elements: Some(vec![
            row(1, "AXTextField", "Subject", 0, 200),
            row(2, "AXButton", "Send", 50, 40),
        ]),
        truncated: None,
        unchanged: None,
    };
    world.elements.receive(table).unwrap();
}

#[tokio::test(start_paused = true)]
async fn runs_lines_in_order_and_says_how_they_ended() {
    let world = World::new(settings());
    let log = on(&world, &["click 10 10", "type \"hello\"", "say \"done\""]).await;
    assert_eq!(log, ["click 10 10 (ok)", "type \"hello\" (ok)", "say \"done\" (ok)"]);
    assert_eq!(world.hands.ran(), ["click 10 10", "type \"hello\"", "say \"done\""]);
}

/// No picture shows it, so the model could not know.
#[tokio::test(start_paused = true)]
async fn a_line_says_that_a_window_of_freefall_itself_was_in_the_way() {
    let world = World::new(settings());
    world.hands.steps_aside.set(true);
    let log = on(&world, &["type \"hello\"", "press return"]).await;
    assert_eq!(
        log,
        [
            "type \"hello\" (ok, a window of Freefall itself was in the way and has stepped aside)",
            "press return (ok)"
        ]
    );
}

/// It opened the same app twice, and then reached for the app switcher.
#[tokio::test(start_paused = true)]
async fn a_line_says_that_what_it_opened_stays_behind() {
    let world = in_mode(Mode::Background);
    world.hands.stays_behind.set(true);
    let runner = world.runner();
    let lines = ["open \"Notes\"".to_owned(), "press return".into()];
    let log = LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
    assert!(log.iter().all(Ended::ran));
    let told = log[0].to_string();
    assert!(told.starts_with("open \"Notes\" (ok, but it stays behind"), "{told}");
    assert!(told.contains("turns Background off in the menu"), "{told}");
    assert_eq!(log[1].to_string(), "press return (ok)");
}

/// The app that lists its elements does it after it sent the picture.
#[tokio::test(start_paused = true)]
async fn only_a_line_with_a_place_waits_for_the_elements() {
    for (lines, ms) in [
        (
            &["press return", "type \"hello\"", "open \"Notes\"", "say \"done\""][..],
            0,
        ),
        (&["press #1"], 300),
        (&["click 10 10"], 300),
        (&["move 10 10", "hold mouse"], 600),
    ] {
        let world = World::new(settings());
        form(&world);
        world.ring.push(frame_at(2, 0.0));
        let start = Instant::now();
        let ended = on(&world, lines).await;
        let waited = start.elapsed() - LINE_TAKES * ended.len() as u32;
        assert_eq!(waited.as_millis(), ms, "{ended:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn lines_that_make_no_sense_never_start() {
    let world = World::new(settings());
    for (lines, why) in [
        (
            &["click 10 10", "click 5000 10"][..],
            "bad line \"click 5000 10\": point 5000,10 outside screenshot",
        ),
        (
            &["press return\nclick 1 1"],
            "more than one line: \"press return\\nclick 1 1\"",
        ),
        (&["hello there"], "not a command: \"hello there\""),
        (&[], "need at least one command"),
    ] {
        let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        let refused = LocalSet::new().run_until(world.runner().act(&lines)).await;
        assert_eq!(refused.unwrap_err(), why);
    }
    assert!(world.hands.calls.borrow().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_no_from_the_user_stops_everything_after_it() {
    let world = World::new(settings());
    form(&world);
    world.decider.score.set(4.0);
    world.user.says_no.set(true);
    let log = on(&world, &["click 10 55", "press return"]).await;
    assert!(log[0].starts_with("click 10 55 (denied: "), "{log:?}");
    assert_eq!(*world.user.asked.borrow(), ["Send it?"]);
    assert_eq!(*world.hands.calls.borrow(), ["withdraw click 10 55"]);
}

#[tokio::test(start_paused = true)]
async fn a_click_is_judged_by_what_the_client_finds_there() {
    let there = |title: &str| element("AXButton", title);
    for (there, log, asked) in [
        (None, "click 10 55 (ok)", &[][..]),
        (Some(there("Save")), "click 10 55 on \"Save\" (ok)", &[]),
        (
            Some(there("Delete account")),
            "click 10 55 on \"Delete account\" (ok)",
            &["Press “Delete account”?"],
        ),
    ] {
        let world = World::new(settings());
        world.hands.there.replace(there.map(Into::into));
        assert_eq!(on(&world, &["click 10 55"]).await, [log]);
        assert_eq!(*world.user.asked.borrow(), asked);
    }
}

#[tokio::test(start_paused = true)]
async fn a_field_is_written_into_after_a_click_and_only_return_asks() {
    let world = World::new(settings());
    let field = element("AXTextArea", "Write a reply");
    world.hands.there.replace(Some(field.into()));
    on(&world, &["click 10 55", "type \"Yes, on Friday\""]).await;
    assert!(world.user.asked.borrow().is_empty());
    on(&world, &["click 10 55", "press return"]).await;
    assert_eq!(*world.user.asked.borrow(), ["Send the message?"]);
}

#[tokio::test(start_paused = true)]
async fn a_key_is_judged_by_what_has_the_keys_in_its_turn() {
    let asks = ["Send the message?"];
    for (lines, asked) in [
        (&["press return"][..], &asks[..]),
        // It was written before the Tab moved them.
        (&["press tab", "press return"], &asks),
        (&["press tab", "type \"I am late\""], &[]),
    ] {
        let world = World::new(settings());
        let message = element("AXTextArea", "Message");
        world.hands.keys.replace(Some(message.into()));
        on(&world, lines).await;
        assert_eq!(*world.user.asked.borrow(), asked, "{lines:?}");
    }
}

/// What has the keys, as its app tells it.
fn keys(role: &str, takes_text: Option<bool>) -> Option<Arc<Element>> {
    let element = element(role, "Sign in");
    Some(Arc::new(Element { takes_text, ..element }))
}

const NO_FIELD: &str = "(refused: no field has the keys: click the field first (for a game without fields: press a))";

/// On a page the letters are shortcuts: in a mail program they throw mails
/// away.
#[tokio::test(start_paused = true)]
async fn nothing_is_typed_where_no_text_takes_it() {
    let (page, button) = (keys("AXWebArea", Some(false)), keys("AXButton", Some(false)));
    let (ana, both) = ("type \"Ana\"", "type \"Ana and Luis\"");
    for (lines, keys, runs) in [
        (&[ana][..], &page, false),
        (&[both], &page, false),
        (&[both], &button, false),
        (&["press tab", ana], &page, false),
        // The body of a mail.
        (&[ana], &keys("AXWebArea", Some(true)), true),
        // Its app does not answer.
        (&[ana], &None, true),
        (&["press a"], &page, true),
    ] {
        let world = World::new(settings());
        world.hands.keys.replace(keys.clone());
        let lines = [lines, &["press return"]].concat();
        let log = on(&world, &lines).await;
        let typed = lines.len() - 2;
        let (ran, how) = if runs { (lines.len(), "(ok)") } else { (typed, NO_FIELD) };
        assert!(
            log[typed].starts_with(lines[typed]) && log[typed].ends_with(how),
            "{log:?}"
        );
        // Not the Return after it, either.
        assert_eq!(world.hands.ran(), lines[..ran], "{keys:?}");
        assert!(runs || world.user.asked.borrow().is_empty(), "nobody is asked about it");
    }
}

/// A list has the keys. Each letter looked for a line there, so nobody may send
/// the text, or say that it is written, before a model has looked.
#[tokio::test(start_paused = true)]
async fn a_text_for_what_may_take_none_needs_a_look() {
    let (drive, list) = (in_mode(Mode::Drive), keys("AXTable", None));
    let by_themselves = World::new(Settings {
        blind: true,
        ..in_mode(Mode::Drive).settings
    });
    for (world, keys, runs) in [
        (&drive, &list, false),
        // A game.
        (&drive, &keys("AXGroup", None), false),
        // It takes a text, or its app says nothing.
        (&drive, &keys("AXTextArea", Some(true)), true),
        (&drive, &keys("AXTextArea", None), true),
        (&drive, &None, true),
        // Its window may be behind another.
        (&in_mode(Mode::Background), &list, true),
        // The user typed it, and sees where it goes.
        (&by_themselves, &list, true),
    ] {
        world.hands.keys.replace(keys.clone());
        let runner = world.runner();
        let lines = ["type \"Hi Ana\"", "say \"Sent.\""].map(str::to_owned);
        let log = LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
        assert_eq!(log.len(), if runs { 2 } else { 1 }, "{keys:?} {log:?}");
        let told = log[0].to_string();
        assert_eq!(told.contains("(error: not_seen: "), !runs, "{told}");
        let news = runner.story.take_news();
        assert_eq!(
            news.iter().any(|news| news.contains("do not say that it is written")),
            !runs
        );
        assert_eq!(runner.halt.stopped(), None);
    }
}

/// A click for a menu went to another chat.
#[tokio::test(start_paused = true)]
async fn a_message_is_not_for_a_stranger() {
    for (line, name, runs) in [
        ("type \"At seven.\"", "Type a message to Bob", false),
        ("press return", "Type a message to Bob", false),
        // It sends nothing.
        ("press cmd+a", "Type a message to Bob", true),
        ("type \"At seven.\"", "Type to search", true),
        ("type \"At seven.\"", "Type a message to Ana", true),
    ] {
        let world = World::new(settings());
        world.hands.stranger.replace(Some("Bob"));
        world.hands.keys.replace(Some(element("AXTextArea", name).into()));
        let runner = world.runner();
        let lines = ["press tab", line, "say \"Sent.\""].map(str::to_owned);
        let log = LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
        assert_eq!(log[1].ran(), runs, "{log:?}");
        assert_eq!(world.hands.ran().len(), if runs { 3 } else { 1 }, "{line} in {name}");
        let news = runner.story.take_news().concat();
        assert_eq!(news.contains("a message to \"Bob\""), !runs, "{news}");
        assert_eq!(runner.halt.stopped(), None, "it may go on from there");
        assert!(runs || world.user.asked.borrow().is_empty(), "nobody is asked about it");
    }
}

#[tokio::test(start_paused = true)]
async fn the_model_hears_how_to_type_after_all_and_may_write_it_again() {
    let world = World::new(settings());
    world.hands.keys.replace(keys("AXWebArea", Some(false)));
    let runner = world.runner();
    let lines = ["type \"Ana\"".to_owned()];
    LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
    assert!(runner.story.take_news()[0].contains("Click the field first"));
    assert_eq!(runner.halt.stopped(), None);
    let turn = runner.repeats.borrow_mut().end_turn(false);
    assert_eq!(turn, Repeat::No, "what did not run is no repeat");
}

/// They said "write", and the model would send it, too.
#[tokio::test(start_paused = true)]
async fn what_they_only_dictated_is_not_sent_and_the_model_goes_on_from_there() {
    let world = World {
        asks: Asks::Announces,
        ..World::new(settings())
    };
    world.user.asked_for.replace(AskedFor::in_words("escribe hola"));
    world.hands.there.replace(Some(element("AXTextArea", "Message").into()));
    let runner = world.runner();
    let lines = ["click 10 55", "type \"hola\"", "press return", "say \"Sent.\""].map(str::to_owned);
    let log = LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
    let refused = log[2].to_string();
    assert!(refused.contains("(refused: they asked you to write it"), "{refused}");
    assert_eq!(world.hands.ran(), lines[..2], "and it does not say that it is sent");
    assert!(runner.story.take_news()[0].contains("not to send it"));
    assert_eq!(runner.halt.stopped(), None);
    assert!(world.user.asked.borrow().is_empty());
}

/// In a dry run no click gives a field the keys.
#[tokio::test(start_paused = true)]
async fn a_dry_run_types_whatever_has_the_keys() {
    let world = in_mode(Mode::DryRun);
    world.hands.keys.replace(keys("AXWebArea", Some(false)));
    let log = on(&world, &["press tab", "type \"Ana\""]).await;
    assert!(log[1].contains("(ok"), "{log:?}");
}

/// A search that opens takes the keys a moment after its shortcut.
#[tokio::test(start_paused = true)]
async fn a_field_may_take_the_keys_a_little_later() {
    for (comes_ms, is_new, runs, within_ms) in [
        (700, false, true, 700..760),
        (1400, false, false, 1000..1060),
        // Nothing has moved them for a while, and nothing will.
        (200, true, false, 0..10),
    ] {
        let world = World::new(settings());
        world.hands.keys.replace(keys("AXWebArea", Some(false)));
        world.hands.report.borrow_mut().is_new = is_new;
        let hands = world.hands.clone();
        let start = Instant::now();
        let log = LocalSet::new()
            .run_until(async {
                tokio::task::spawn_local(async move {
                    sleep(Duration::from_millis(comes_ms)).await;
                    hands.keys.replace(keys("AXTextField", Some(true)));
                });
                world.act(&["type \"Ana\""]).await
            })
            .await;
        assert_eq!(log[0].ends_with("(ok)"), runs, "{log:?}");
        let waited = start.elapsed().as_millis() as u64;
        assert!(within_ms.contains(&waited), "{waited} ms for {comes_ms} ms");
    }
}

#[tokio::test(start_paused = true)]
async fn who_is_never_asked_waits_only_for_the_field_of_a_text() {
    for (line, asks, needs) in [
        ("press return", Asks::First, true),
        ("press return", Asks::Announces, true),
        ("press return", Asks::Never, false),
        ("type \"Ana\"", Asks::Never, true),
    ] {
        let world = World {
            asks,
            ..World::new(settings())
        };
        world.hands.keys.replace(keys("AXTextField", Some(true)));
        on(&world, &["press tab", line]).await;
        assert_eq!(world.hands.asked_keys.get() > 0, needs, "{line} {asks:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_mode_refuses_lines_before_the_client_hears_of_them() {
    let world = in_mode(Mode::Background);
    let log = on(
        &world,
        &["hold shift", "press cmd+space", "type \"notes\"", "release shift"],
    )
    .await;
    assert_eq!(world.hands.ran(), ["hold shift"]);
    assert_eq!(log[1], "press cmd+space (refused: background mode)");
    let guide = in_mode(Mode::Guide);
    on(&guide, &["click 1 1", "say \"click there\""]).await;
    assert_eq!(guide.hands.ran(), ["say \"click there\""]);
}

#[tokio::test(start_paused = true)]
async fn a_failed_line_ends_the_turn_and_tells_what_to_do_instead() {
    let world = in_mode(Mode::Background);
    world.hands.fails.borrow_mut().push_back(Some("no_target_app: none"));
    let runner = world.runner();
    let lines = ["type \"x\"".to_owned(), "press return".into()];
    let log = LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
    assert_eq!(
        (log.len(), log[0].to_string().as_str()),
        (1, "type \"x\" (error: no_target_app: none)")
    );
    assert_eq!(runner.halt.stopped(), None);
    assert!(
        runner
            .story
            .take_news()
            .last()
            .unwrap()
            .contains("Write open \"App name\"")
    );

    // One that may have done something, or that nothing helps against, stops
    // the run.
    for why in ["target_changed: it left the front while typing", "no_target_app"] {
        let world = World::new(settings());
        world.hands.fails.borrow_mut().push_back(Some(why));
        let runner = world.runner();
        LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
        assert!(runner.halt.stopped().is_some(), "{why}");
    }
}

/// A menu that closed, a list that moved: nothing was pressed, and the model
/// sees what there is now.
#[tokio::test(start_paused = true)]
async fn an_element_that_is_gone_ends_the_turn_and_not_the_task() {
    for mode in [Mode::Drive, Mode::Background] {
        let world = in_mode(mode);
        form(&world);
        world.hands.fails.borrow_mut().push_back(Some("stale_target"));
        let runner = world.runner();
        // The turn before did the same.
        let same = Command {
            written: "press #2".into(),
            ..line("press return")
        };
        runner.repeats.borrow_mut().refuse(&same);
        runner.repeats.borrow_mut().end_turn(true);
        let lines = ["press #2".to_owned(), "press return".into()];
        let log = LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
        assert_eq!(log.len(), 1, "the rest was written for another screen");
        assert_eq!(runner.halt.stopped(), None);
        let turn = runner.repeats.borrow_mut().end_turn(false);
        assert_eq!(turn, Repeat::No, "what did not run is no repeat");
    }
}

/// Return began a new line there. The model must not say that it is sent, and
/// may press what sends it.
#[tokio::test(start_paused = true)]
async fn a_text_that_stays_in_its_field_was_not_sent() {
    let world = World::new(settings());
    world.user.asked_for.replace(AskedFor::in_words("tell Ana I'm late"));
    world.hands.there.replace(Some(element("AXTextArea", "Message").into()));
    let ends = [None, None, Some("still_there")];
    world.hands.fails.borrow_mut().extend(ends);
    let runner = world.runner();
    let act = |lines: &[&str]| {
        let lines: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
        let runner = runner.clone();
        async move { runner.act(&lines).await.unwrap() }
    };
    LocalSet::new()
        .run_until(async {
            let log = act(&["click 10 55", "type \"I'm late\"", "press return", "say \"Sent.\""]).await;
            assert_eq!(world.hands.ran().last().unwrap(), "press return", "and it says nothing");
            assert!(
                log[2]
                    .to_string()
                    .contains("(error: still_there: the text is still in its field")
            );
            assert!(runner.story.take_news()[0].contains("do not say that it was sent"));
            assert_eq!(runner.halt.stopped(), None);
            world.hands.there.replace(Some(element("AXButton", "Send").into()));
            assert!(runner.halt.new_turn(), "it was written as if it had gone");
            act(&["click 90 55", "say \"Sent.\""]).await;
        })
        .await;
    assert_eq!(*world.hands.sent.borrow(), ["press return", "click 90 55"]);
    assert_eq!(world.hands.ran().last().unwrap(), "say \"Sent.\"");
    assert!(world.user.asked.borrow().is_empty());
}

/// The app closed nothing, or asks something before it does; or another tab has
/// moved. The model must not say that it is done, and what was to follow does not
/// run.
#[tokio::test(start_paused = true)]
async fn what_the_app_did_not_do_is_not_done() {
    for (line, code, told) in [
        ("press cmd+w", "not_closed", "do not say that it is closed"),
        ("press cmd+w", "asks_first", "the app asks something first"),
        ("drag 100 10 700 10", "not_moved", "do not say that it was moved"),
    ] {
        let world = World::new(settings());
        world.hands.fails.borrow_mut().push_back(Some(code));
        let runner = world.runner();
        let lines = [line, "press cmd+w", "say \"Done.\""].map(String::from);
        let log = LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
        assert_eq!(world.hands.ran(), [line]);
        assert!(log[0].to_string().contains(&format!("(error: {code}: ")), "{}", log[0]);
        assert!(runner.story.take_news()[0].contains(told));
        assert_eq!(runner.halt.stopped(), None, "it looks again");
    }
}

/// A download that waits for a box to be ticked. The model must not say that it
/// has it, and nothing that was to follow runs.
#[tokio::test(start_paused = true)]
async fn a_click_on_what_is_greyed_out_did_nothing() {
    let button = |is_disabled| {
        let button = element("AXButton", "Download");
        Some(Arc::new(Element { is_disabled, ..button }))
    };
    // The box was ticked by the line before: a page takes a moment to show that.
    for (enabled_after, works) in [(None, false), (Some(100), true)] {
        let world = World::new(settings());
        world.hands.there.replace(button(true));
        let page = async {
            if let Some(ms) = enabled_after {
                sleep(LINE_TAKES + Duration::from_millis(ms)).await;
                world.hands.there.replace(button(false));
            }
        };
        let lines = ["click 10 55", "say \"Downloaded.\""];
        let (log, ()) = tokio::join!(on(&world, &lines), page);
        assert_eq!(world.hands.ran(), lines[..if works { 2 } else { 1 }]);
        assert_eq!(log[0] == "click 10 55 on \"Download\" (ok)", works, "{log:?}");
        let grey = "click 10 55 (error: element_disabled: \"Download\" is greyed out, so do not say that it worked.";
        assert_eq!(log[0].starts_with(grey), !works, "{log:?}");
    }
}

/// The user says "send it" of a text that waits in Claude Code. The model must
/// not say that it did.
#[tokio::test(start_paused = true)]
async fn what_no_key_can_hurry_was_not_sent() {
    let world = World::new(settings());
    world.hands.fails.borrow_mut().push_back(Some("compacting"));
    let runner = world.runner();
    let lines = ["press ctrl+x", "press ctrl+s", "done \"Sent.\""].map(str::to_owned);
    let log = LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
    let [first] = &log[..] else { panic!("{log:?}") };
    assert!(
        first.to_string().contains("(error: compacting: Claude Code is"),
        "{first}"
    );
    assert!(runner.story.take_news()[0].contains("never that it was sent"));
    assert_eq!((runner.halt.stopped(), runner.story.said().len()), (None, 0));
}

#[tokio::test(start_paused = true)]
async fn a_drawing_that_fails_does_not_end_anything() {
    let world = World::new(Settings {
        draw: true,
        ..settings()
    });
    world.hands.fails.borrow_mut().push_back(Some("drawing paused"));
    let log = on(&world, &["circle 10 10 5", "click 1 1"]).await;
    assert_eq!(log, ["circle 10 10 5 (error: drawing paused)", "click 1 1 (ok)"]);
}

#[tokio::test(start_paused = true)]
async fn a_field_that_refuses_focus_is_judged_again() {
    let world = World::new(settings());
    form(&world);
    world.hands.fails.borrow_mut().push_back(Some("ax_focus_failed"));
    let log = on(&world, &["type #1 \"hello\""]).await;
    assert_eq!(
        *world.hands.calls.borrow(),
        ["try type #1 \"hello\"", "run type #1 \"hello\""]
    );
    assert_eq!(log, ["type #1 \"hello\" on \"Subject\" (ok)"]);
}

/// By the end of the count its place may look different: next to a video, or under
/// the pointer.
#[tokio::test(start_paused = true)]
async fn what_they_let_go_runs_where_the_same_thing_is_there_still() {
    for (line, then, ended) in [
        ("click 420 320", Some("Send"), r#"on "Send" (ok)"#),
        ("click 420 320", Some("Delete"), "(error: stale_target)"),
        ("click 420 320", None, "(error: stale_target)"),
        // Of its two ends one may be another by now.
        ("drag 420 320 600 500", Some("Send"), "(error: stale_target)"),
    ] {
        let world = World {
            asks: Asks::Announces,
            ..World::new(settings())
        };
        world.hands.reacts.set(false);
        world.hands.there.replace(Some(element("AXButton", "Send").into()));
        world.user.thinks.set(Duration::from_secs(3));
        world.ring.push(screen(2, 0.0, None));
        let changes = async {
            sleep(Duration::from_secs(1)).await;
            world
                .ring
                .push(screen(3, 1.0, Area::within(400, 300, 40, 40, 1000, 800)));
            world
                .hands
                .there
                .replace(then.map(|name| element("AXButton", name).into()));
        };
        let (log, ()) = LocalSet::new()
            .run_until(futures_util::future::join(world.act(&[line]), changes))
            .await;
        assert_eq!(log, [format!("{line} {ended}")]);
        assert_eq!(world.user.asked.borrow().len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_line_for_a_screen_that_is_gone_does_not_run() {
    let world = World::new(settings());
    world.hands.reacts.set(false);
    // Nobody let it go for that place.
    world.hands.there.replace(Some(element("AXButton", "Open").into()));
    world.ring.push(screen(2, 0.0, None));
    let runner = world.runner();
    let lines = ["wait 5".to_owned(), "click 420 320".into(), "press return".into()];
    let changes = async {
        sleep(Duration::from_millis(2)).await;
        world
            .ring
            .push(screen(3, 1.0, Area::within(400, 300, 40, 40, 1000, 800)));
        tokio::time::advance(Duration::from_secs(2)).await;
    };
    let (log, ()) = LocalSet::new()
        .run_until(futures_util::future::join(runner.act(&lines), changes))
        .await;
    assert_eq!(log.unwrap()[1].to_string(), "click 420 320 (error: stale_target)");
    assert_eq!(
        (world.hands.ran(), runner.halt.stopped()),
        (vec!["wait 5".to_owned()], None)
    );
}

#[tokio::test(start_paused = true)]
async fn nothing_acts_on_a_screen_from_before_a_hold() {
    let mut world = World::new(Settings {
        draw: true,
        ..settings()
    });
    world.hold.report(Some("a password field".into()));
    let log = on(&world, &["click 10 10", "type \"x\""]).await;
    assert!(log.len() == 1 && log[0].contains("a password field"), "{log:?}");
    assert!(world.hands.ran().is_empty());
    // Escape and another app get them out of there, and an answer says why.
    let ways_out = [
        "press escape",
        "open \"Terminal\"",
        "tab \"notes\"",
        "answer \"Close it\"",
    ];
    let log = on(&world, &ways_out).await;
    assert_eq!(world.hands.ran(), ways_out, "{log:?}");
    // And so does what is about nothing on it.
    world.settings.blind = true;
    on(&world, &["type \"x\""]).await;
    assert_eq!(world.hands.ran()[ways_out.len()..], ["type \"x\""]);
}

#[tokio::test(start_paused = true)]
async fn the_mouse_is_let_go_where_it_went_down() {
    let world = World::new(settings());
    let path = ["move 10 10", "hold mouse", "move 500 500"];
    on(&world, &path).await;
    assert_eq!(
        world.hands.ran(),
        [
            "move 10 10",
            "hold mouse",
            "move 500 500",
            "move 10 10",
            "release mouse"
        ]
    );
    let world = World::new(settings());
    on(&world, &["move 10 10", "hold mouse", "move 500 500", "release mouse"]).await;
    assert_eq!(world.hands.ran().len(), 4);
    let world = World::new(settings());
    let both = ["move 1 1", "hold mouse right", "move 2 2", "hold mouse"];
    on(&world, &both).await;
    assert_eq!(
        world.hands.ran()[4..],
        ["move 2 2", "release mouse", "move 1 1", "release mouse right"]
    );
}

#[tokio::test(start_paused = true)]
async fn the_mouse_never_goes_down_at_an_unknown_place() {
    let world = World::new(settings());
    let log = on(&world, &["hold mouse", "move 5 5"]).await;
    assert_eq!(log, ["hold mouse (refused: hold mouse needs a move or click first)"]);
    assert!(world.hands.calls.borrow().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_long_reply_goes_on_the_card_too() {
    let world = World::new(Settings {
        draw: true,
        ..settings()
    });
    let long = |verb: &str| format!("{verb} \"{}\"", "word ".repeat(30));
    let runner = world.runner();
    let lines = [long("note"), long("say")];
    LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
    let ran = world.hands.ran();
    let cards: Vec<_> = ran.iter().filter(|line| line.starts_with("answer")).collect();
    assert!(
        cards.len() == 1 && cards[0].starts_with("answer \"word word"),
        "{ran:?}"
    );
    assert_eq!(runner.story.said().len(), 1);
    assert!(runner.turned().asks(), "no model wrote the card");
}

#[tokio::test(start_paused = true)]
async fn pointing_at_an_element_uses_its_place() {
    let world = World::new(settings());
    form(&world);
    let log = on(&world, &["point 10 55", "point 700 700"]).await;
    assert_eq!(world.hands.ran(), ["point #2", "point 700 700"]);
    assert_eq!(log[0], "point 10 55 (ok)");
}

#[tokio::test(start_paused = true)]
async fn lines_about_the_run_itself_take_effect() {
    let world = World::new(settings());
    world.tasks.add("open Notes", true);
    let runner = world.runner();
    let lines = [
        "note \"blue\"",
        "task add \"next\"",
        "task done 9",
        "open \"Notes\"",
        "inspect 10 10 100 100",
    ];
    let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    world.ring.push(screen(2, 0.0, None));
    LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
    assert_eq!(world.tasks.notes(1), ["blue"]);
    assert_eq!(
        runner.story.take_news(),
        ["task #2 added (queued)", "task #9 not found"]
    );
    assert_eq!(
        (runner.opened().as_deref(), runner.zooms.borrow().len()),
        (Some("Notes"), 1)
    );
}

/// Only the app knows whose tab that is.
#[tokio::test(start_paused = true)]
async fn after_a_tab_nobody_looks_for_the_app_that_was_opened_before() {
    let runner = World::new(settings()).runner();
    let lines = ["open \"Notes\"", "tab \"Audio\""].map(String::from);
    LocalSet::new().run_until(runner.act(&lines)).await.unwrap();
    assert_eq!(runner.opened(), None);
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_the_question_the_user_was_asked() {
    let world = World::new(settings());
    let runner = world.runner();
    world.decider.delay.set(Duration::from_secs(3));
    let lines = ["click 10 10".to_owned()];
    let stop = async {
        sleep(Duration::from_millis(50)).await;
        runner.stop("you said stop");
        std::future::pending::<()>().await
    };
    let log = LocalSet::new()
        .run_until(unless(stop, runner.act(&lines)))
        .await
        .unwrap()
        .unwrap();
    assert!(log.is_empty());
    assert_eq!(*world.hands.calls.borrow(), ["withdraw click 10 10"]);
}
