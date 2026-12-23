//! What the rules find, and what they find wrongly.

use std::time::{Duration, UNIX_EPOCH};

use serde::Deserialize;

use super::*;
use crate::Times;

/// An order of nobody. One that did not work says what was `wrong`.
#[derive(Deserialize)]
struct Known {
    #[serde(flatten)]
    order: Entry,
    wrong: Option<String>,
}

/// A line with what came of it.
type Line = (&'static str, &'static str);

/// So many seconds after the first one. It was over after one second.
fn order(at: u64, said: &str, lines: &[Line], ended: End) -> Entry {
    let did = |&(line, how): &Line| {
        let mut did = match how {
            "ok" | "nothing changed" => Did::ran(line, None, 500),
            why => Did::did_not_run(line, why, 500),
        };
        if how == "nothing changed" {
            did.changed_nothing();
        }
        did
    };
    Entry {
        at: (UNIX_EPOCH + Duration::from_secs(1_800_000_000 + at)).into(),
        said: said.into(),
        by: By::Voice,
        app: Some("Safari".into()),
        did: lines.iter().map(did).collect(),
        ended,
        why: None,
        ms: Times {
            end: 1000,
            ..Times::default()
        },
        talk_ms: None,
        changed: None,
    }
}

/// Why the first of them is in the list.
fn because(orders: &[Entry]) -> Vec<String> {
    let first = &orders[0];
    let listed = tried(orders.to_vec()).into_iter().find(|tried| tried.order == *first);
    listed.map(|tried| tried.because).unwrap_or_default()
}

/// Of an order with these lines, which was done.
fn after(lines: &[Line]) -> Vec<String> {
    because(&[order(0, "do it", lines, End::Done)])
}

#[test]
fn of_forty_orders_it_finds_most_that_did_not_work_and_hardly_another() {
    let lines = include_str!("orders.jsonl").lines();
    let known: Vec<Known> = lines.map(|line| serde_json::from_str(line).unwrap()).collect();
    let listed = tried(known.iter().map(|known| known.order.clone()).collect());
    let is_listed = |known: &&Known| listed.iter().any(|tried| tried.order == known.order);
    let said = |known: &[&Known]| known.iter().map(|known| known.order.said.clone()).collect::<Vec<_>>();
    let (wrong, fine): (Vec<_>, Vec<_>) = known.iter().partition(|known| known.wrong.is_some());
    assert_eq!((wrong.len(), fine.len()), (20, 20));
    let (_, missed): (Vec<_>, Vec<_>) = wrong.iter().copied().partition(is_listed);
    // They look like any other that worked.
    assert_eq!(said(&missed), ["Close the window.", "Llama a mamá."]);
    let (too_many, _): (Vec<_>, Vec<_>) = fine.iter().copied().partition(is_listed);
    // They had heard enough.
    assert_eq!(said(&too_many), ["Read me the news."]);
}

#[test]
fn the_newest_is_the_first_whenever_it_was_over() {
    let failed = |at, said| order(at, said, &[], End::Failed);
    let listed = tried(vec![failed(5, "two"), failed(9, "three"), failed(1, "one")]);
    let said: Vec<_> = listed.iter().map(|tried| &*tried.order.said).collect();
    assert_eq!(said, ["three", "two", "one"]);
    assert!(tried(vec![]).is_empty());
}

#[test]
fn a_program_reads_the_order_and_why_it_is_there() {
    let mut failed = order(0, "tidy up", &[], End::Failed);
    failed.why = Some("no network".into());
    let line = serde_json::to_value(&tried(vec![failed.clone()])[0]).unwrap();
    assert_eq!(
        (&line["said"], &line["because"][0]),
        (&"tidy up".into(), &"failed: no network".into())
    );
    failed.why = None;
    assert_eq!(because(&[failed.clone()]), ["failed"]);
    // It was for somebody at work, who did not need it.
    failed.said = "muchas gracias".into();
    assert_eq!(because(&[failed]), [""; 0]);
}

#[test]
fn a_refused_line_counts_until_another_one_does_something() {
    const NO: &str = "error: stale_target";
    for (lines, expected) in [
        (&[("click 1 2", NO)][..], &["refused: click 1 2"][..]),
        (&[("click 1 2", "ok"), ("press return", NO)], &["refused: press return"]),
        (&[("click 1 2", NO), ("done \"so\"", "ok")], &["refused: click 1 2"]),
        (&[("click 1 2", NO), ("press return", "ok")], &[]),
        (
            &[("click 1 2", "denied: it buys something (nobody answered)")],
            &["refused: click 1 2"],
        ),
        // The user did not want it, or there was no need for it.
        (&[("click 1 2", "denied: it closes the window (not confirmed)")], &[]),
        (
            &[("click 1 2", "denied: it closes the window (stopped by the user)")],
            &[],
        ),
        (
            &[("click 1 2", "not run: the screen changed after that screenshot")],
            &[],
        ),
        (&[("click 1 2", "skipped: interrupted")], &[]),
        (&[("cancel any", "error: nothing_to_cancel")], &[]),
        (&[("cancel any", "error: not_closed")], &["refused: cancel any"]),
    ] {
        assert_eq!(after(lines), expected, "{lines:?}");
    }
}

#[test]
fn a_line_that_changes_nothing_counts_unless_nobody_would_see_it() {
    const NOTHING: &str = "nothing changed";
    for (line, counts) in [
        ("press return", true),
        ("scroll 10 10 down 3", true),
        ("type \"hello\"", true),
        ("open \"Notes\"", true),
        // It is in front.
        ("open \"Safari\"", false),
        ("press cmd+c", false),
        ("press cmd+shift+c", true),
        ("press tab", false),
        ("copy 1 2 3 4", false),
        ("hold shift", false),
        // It is in front already.
        ("tab \"Inbox\"", false),
    ] {
        assert_eq!(!after(&[(line, NOTHING)]).is_empty(), counts, "{line}");
        assert!(after(&[(line, NOTHING), ("click 1 2", "ok")]).is_empty(), "{line}");
    }
    assert_eq!(
        after(&[("press return", NOTHING)]),
        ["nothing changed after: press return"]
    );
}

#[test]
fn what_they_stopped_themselves_counts() {
    for (ended, expected) in [
        (End::ByEsc, &["stopped by Esc"][..]),
        (End::ByVoice, &["stopped by voice"]),
        (End::ByHand, &["stopped by hand"]),
        // The app closed.
        (End::Stopped, &[]),
        (End::Asked, &[]),
        (End::Silent, &[]),
        (End::WentOn, &[]),
    ] {
        assert_eq!(because(&[order(0, "do it", &[], ended)]), expected);
    }
}

#[test]
fn the_same_order_again_counts_unless_it_makes_sense_twice() {
    const DID: &[Line] = &[("click 1 2", "ok")];
    let again = |said: &str, lines: &[Line], after: u64, next: &str| {
        because(&[order(0, said, lines, End::Done), order(after, next, DID, End::Done)])
    };
    assert_eq!(
        again("Abre la última factura.", DID, 9, "¡abre la ultima, factura!"),
        ["said again 9 s later"]
    );
    assert_eq!(again("Open it", DID, 9, "Hey, open it again please").len(), 1);
    assert_eq!(again("Open it", DID, 61, "open it").len(), 1);
    assert_eq!(
        again("Open it", DID, 62, "open it").len(),
        0,
        "a minute after it was over"
    );
    for (said, line) in [
        ("louder", "press volumeup"),
        ("un poco más alto", "press volumeup"),
        ("cierra la pestaña", "press cmd+w"),
        ("deshaz", "press cmd+z"),
        ("baja", "scroll 1 2 down 3"),
        ("pulsa siguiente", "click @\"Siguiente\""),
        ("go back", "click @\"Back\""),
        ("open another one", "press cmd+shift+n"),
    ] {
        assert!(again(said, &[(line, "ok")], 5, said).is_empty(), "{said}");
        // The first time it did nothing.
        assert_eq!(again(said, &[], 5, said), ["said again 5 s later"], "{said}");
    }
    assert!(again("yes", &[], 5, "Yes!").is_empty(), "it is no order");
    assert!(again("(7 letters)", DID, 5, "(7 letters)").is_empty(), "nobody knows");
    // Something else came in between, and the program took it up again.
    let [mut first, mut next] = [0, 5].map(|at| order(at, "tidy up", DID, End::Done));
    (first.ended, next.by) = (End::WentOn, By::Again);
    assert!(because(&[first.clone(), next.clone()]).is_empty());
    first.ended = End::Done;
    assert_eq!(because(&[first, next]).len(), 1, "they chose it from the list");
}

#[test]
fn the_next_words_can_say_that_it_went_wrong() {
    const DID: &[Line] = &[("click 1 2", "ok")];
    let says = |ended: End, lines: &[Line], at: u64, next: &str| {
        because(&[
            order(0, "open the last one", lines, ended),
            order(at, next, DID, End::Done),
        ])
    };
    for words in ["Eso no.", "otra vez"] {
        assert_eq!(says(End::Done, DID, 9, words), [format!("then they said: {words}")]);
        assert!(says(End::Done, DID, 62, words).is_empty(), "{words}: long after that");
        assert!(says(End::Silent, &[], 9, words).is_empty(), "{words}: to somebody else");
        assert!(says(End::Asked, &[], 9, words).is_empty(), "{words}: to a question");
    }
    assert!(says(End::Done, DID, 9, "Close it").is_empty());
    // They want more of the same.
    const NEXT: &[Line] = &[("press nexttrack", "ok")];
    assert!(says(End::Done, NEXT, 9, "again").is_empty());
    assert_eq!(says(End::Done, NEXT, 9, "not that one").len(), 1);
    // Something else came in between, which they had not said.
    let [mut other, mut next] = [3, 6].map(|at| order(at, "wrong", DID, End::Done));
    other.by = By::Again;
    let first = order(0, "open it", DID, End::Done);
    assert_eq!(because(&[first.clone(), other.clone(), next.clone()]).len(), 1);
    next.said = "Close it".into();
    assert!(because(&[first, other, next]).is_empty());
}

#[test]
fn a_slow_start_counts_without_the_time_that_they_were_asked() {
    let slow = |action: i64, waited: Option<i64>| {
        let mut order = order(0, "do it", &[], End::Done);
        order.ms = Times {
            action: Some(action),
            waited,
            ..order.ms
        };
        because(&[order])
    };
    assert_eq!(slow(4210, None), ["4.2 s to the first action"]);
    assert_eq!(slow(3000, None), [""; 0]);
    assert_eq!(slow(9000, Some(6500)), [""; 0]);
    assert_eq!(slow(9999, Some(6500)).len(), 1);
}
