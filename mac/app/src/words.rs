//! What the user asked for and what came of it, in words for them: a line such
//! as `click 712 116` on `"Send"` is told as `Clicked "Send"`.

use std::borrow::Cow;
use std::sync::LazyLock;

use freefall_instant::in_words;
use freefall_lines::{drawing, verb_of};
use freefall_protocol::brain::{End, Order, OrderLine};
use freefall_text::pattern::{Pattern, group};
use freefall_text::text::squash;

/// What stands after the verb of a line, without what a model puts around it.
static REST: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r"[^A-Za-z_]*[A-Za-z_]*\s*(.*?)`*$"));
/// What a line looks for on the screen.
static LOOKS_FOR: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r#"[^@]*@("(?:[^"\\]|\\.)*"|\(\d+ letters?\))"#));
/// It stands in place of a text that can be a secret.
static COUNT: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r"\((\d+) (letters?)\)"));

/// How the reason ends when a line was denied, and who said no then.
const DENIED: [(&str, &str); 3] = [
    ("(not confirmed)", "you said no"),
    ("(stopped by the user)", "you stopped it"),
    ("(nobody answered)", "you were asked, and did not answer"),
];

/// What came of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Came {
    Done,
    /// It ran, and the screen was the same after it.
    NothingChanged,
    /// For this reason.
    NotDone(String),
}

/// On one line.
pub fn asked(order: &Order) -> String {
    match squash(&order.said) {
        said if !said.is_empty() => plain(&said),
        _ if order.ended == End::Failed => "Not understood".into(),
        _ => "Without words".into(),
    }
}

/// As they can be said once more. `None`: they are hidden, or there are none.
pub fn to_say_again(order: &Order) -> Option<&str> {
    let said = order.said.trim();
    let is_there = !said.is_empty() && !COUNT.is_whole(said);
    is_there.then_some(said)
}

pub fn ended(order: &Order) -> &'static str {
    match order.ended {
        End::Done if order.did.is_empty() => "It answered you",
        End::Done => "Done",
        End::Asked => "It asked you something",
        End::Silent => "It was for somebody else",
        End::WentOn => "You went on before it was done",
        End::Failed => "It did not work",
        End::ByEsc => "You stopped it with Esc",
        End::ByVoice => "You stopped it by voice",
        End::ByHand => "You stopped it",
        End::Stopped => "It was stopped",
    }
}

/// `None`: nobody said it.
pub fn why(order: &Order) -> Option<String> {
    order.why.as_deref().map(plain)
}

pub fn did(OrderLine { line, on, .. }: &OrderLine) -> String {
    let verb = verb_of(line).unwrap_or_default();
    let rest = REST.at_start(line).map_or("", |found| group(&found, 1));
    let to = |did: &str| {
        let looks_for = || LOOKS_FOR.at_start(line).map(|found| group(&found, 1));
        let it = on.as_deref().or_else(looks_for);
        it.map_or_else(|| did.into(), |it| format!("{did} {it}"))
    };
    let into = |did: &str| {
        let on = on.iter().map(|on| format!(" in {on}")).collect::<String>();
        format!("{did} {rest}{on}")
    };
    let at = |did: &str| format!("{did} {}", on.as_deref().unwrap_or("something"));
    let told = match &*verb {
        "click" => to("Clicked"),
        "double" => to("Double-clicked"),
        "press" if rest.starts_with(['#', '@']) => to("Clicked"),
        "press" => into("Pressed"),
        "type" => into("Typed"),
        "focus" => to("Went to"),
        "tab" if rest == "last" => "Went to the last tab of the terminal".into(),
        "tab" if rest.parse::<u8>().is_ok() => format!("Went to tab {rest} of the terminal"),
        "tab" => format!("Went to {rest}"),
        "open" => format!("Opened {}", rest.trim_matches('"')),
        "cancel" => "Cancelled what an app asked".into(),
        "hold" => format!("Held {}", held(rest)),
        "release" => format!("Let go of {}", held(rest)),
        "drag" => "Dragged".into(),
        "move" => "Moved the pointer".into(),
        "scroll" => "Scrolled".into(),
        "copy" => "Copied a picture".into(),
        "wait" => "Waited".into(),
        "inspect" => "Looked closer".into(),
        "show" => "Gave you time to look".into(),
        "stop" => "Stopped what went on".into(),
        "tasks" => "Looked at your tasks".into(),
        "say" => format!("Told you something: {rest}"),
        "done" => format!("Said that it was done: {rest}"),
        "note" => format!("Took a note: {rest}"),
        "task" => format!("Kept a task for later: {rest}"),
        "delegate" => format!("Began a task in the background: {rest}"),
        "learn" => format!("Learned a word: {rest}"),
        "unlearn" => format!("Forgot a word: {rest}"),
        "answer" => "Answered".into(),
        "point" => at("Pointed at"),
        "box" | "highlight" => at("Highlighted"),
        "circle" | "ellipse" => at("Circled"),
        "label" | "text" | "card" => "Wrote something on the screen".into(),
        "erase" => "Erased a drawing".into(),
        "clear" => "Cleared the drawings".into(),
        verb if drawing::draws(verb) => "Drew something on the screen".into(),
        _ => format!("Wrote what is no command: {line}"),
    };
    plain(&told)
}

fn held(it: &str) -> &str {
    match it {
        "all" => "everything",
        it if it.starts_with("mouse") => "the mouse button",
        it => it,
    }
}

pub fn came(line: &OrderLine) -> Came {
    match &*line.how {
        OrderLine::OK => Came::Done,
        OrderLine::NOTHING_CHANGED => Came::NothingChanged,
        how => Came::NotDone(plain(&why_not(how))),
    }
}

/// It is written for a model.
fn why_not(how: &str) -> Cow<'_, str> {
    let (kind, why) = how.split_once(": ").unwrap_or_default();
    match kind {
        "error" => in_words(why),
        "denied" => match DENIED.iter().find(|(end, _)| why.ends_with(end)) {
            Some((_, who)) => (*who).into(),
            None => format!("it may not do that: {why}").into(),
        },
        "not run" if why.starts_with("the user was asked") => "you were asked, and said something else".into(),
        "not run" | "skipped" => why.into(),
        _ => how.into(),
    }
}

/// `(7 letters)` is "7 hidden letters".
fn plain(text: &str) -> String {
    COUNT.replace(text, |count| format!("{} hidden {}", group(count, 1), group(count, 2)))
}

#[cfg(test)]
mod tests {
    use freefall_protocol::brain::By;

    use super::*;

    fn line(line: &str, on: Option<&str>, how: &str) -> OrderLine {
        OrderLine {
            line: line.into(),
            on: on.map(String::from),
            how: how.into(),
            after_ms: 400,
        }
    }

    fn order(said: &str, ended: End) -> Order {
        Order {
            at: 0.0,
            said: said.into(),
            by: By::Voice,
            app: None,
            did: vec![],
            ended,
            why: None,
            took_ms: 900,
        }
    }

    #[test]
    fn a_line_is_told_as_what_was_done() {
        let save = Some("\"Save\"");
        for (written, on, told) in [
            ("click 712 116", None, "Clicked"),
            ("- `click 712 116 right`", save, "Clicked \"Save\""),
            (
                "click 712 116",
                Some("the button in \"Mail\""),
                "Clicked the button in \"Mail\"",
            ),
            ("click @\"Send it\" right", None, "Clicked \"Send it\""),
            ("press #1", save, "Clicked \"Save\""),
            ("press @\"Send\"", None, "Clicked \"Send\""),
            ("double 1 2", save, "Double-clicked \"Save\""),
            ("focus #1", save, "Went to \"Save\""),
            ("press cmd+shift+t", None, "Pressed cmd+shift+t"),
            ("press return", Some("\"Message\""), "Pressed return in \"Message\""),
            ("hold shift", None, "Held shift"),
            ("hold mouse right", None, "Held the mouse button"),
            ("release mouse", None, "Let go of the mouse button"),
            ("release all", None, "Let go of everything"),
            ("open \"Notes\"", None, "Opened Notes"),
            ("tab \"Audio\"", None, "Went to \"Audio\""),
            ("- `tab 3`", None, "Went to tab 3 of the terminal"),
            ("tab last", None, "Went to the last tab of the terminal"),
            ("cancel", None, "Cancelled what an app asked"),
            ("cancel any", None, "Cancelled what an app asked"),
            ("scroll 640 212 down 3", save, "Scrolled"),
            ("wait 300", None, "Waited"),
            ("tasks", None, "Looked at your tasks"),
            ("point", None, "Pointed at something"),
            ("circle", save, "Circled \"Save\""),
            ("highlight", None, "Highlighted something"),
            ("label", save, "Wrote something on the screen"),
            ("arrow", None, "Drew something on the screen"),
            ("answer", None, "Answered"),
            ("erase", None, "Erased a drawing"),
            ("clear", None, "Cleared the drawings"),
        ] {
            assert_eq!(did(&line(written, on, "ok")), told, "{written}");
        }
    }

    #[test]
    fn a_text_that_is_not_kept_is_said_to_be_hidden() {
        for (written, on, told) in [
            ("type (7 letters)", None, "Typed 7 hidden letters"),
            (
                "type (12 letters)",
                Some("\"Message\""),
                "Typed 12 hidden letters in \"Message\"",
            ),
            ("press (1 letter)", None, "Pressed 1 hidden letter"),
            ("click @(1 letter)", None, "Clicked 1 hidden letter"),
            ("click 1 2", Some("(1 letter)"), "Clicked 1 hidden letter"),
            ("say (16 letters)", None, "Told you something: 16 hidden letters"),
            (
                "delegate (7 letters)",
                None,
                "Began a task in the background: 7 hidden letters",
            ),
            ("(9 letters)", None, "Wrote what is no command: 9 hidden letters"),
        ] {
            assert_eq!(did(&line(written, on, "ok")), told, "{written}");
        }
        let hidden = order("(22 letters)", End::Done);
        assert_eq!((&*asked(&hidden), to_say_again(&hidden)), ("22 hidden letters", None));
        let failed = Order {
            why: Some("“(22 letters)” did not run: no app or folder by that name".into()),
            ..order("(22 letters)", End::Failed)
        };
        let told = why(&failed).unwrap();
        assert_eq!(told, "“22 hidden letters” did not run: no app or folder by that name");
    }

    #[test]
    fn what_did_not_run_says_why() {
        for (how, told) in [
            ("error: no_echo", "the terminal does not show the text"),
            ("error: bad_command: scroll needs a number", "scroll needs a number"),
            (
                "error: cannot type (7 letters) here",
                "cannot type 7 hidden letters here",
            ),
            ("denied: risk 0.80 (not confirmed)", "you said no"),
            ("denied: it sends (stopped by the user)", "you stopped it"),
            (
                "denied: it sends (nobody answered)",
                "you were asked, and did not answer",
            ),
            (
                "denied: dangerous shell text",
                "it may not do that: dangerous shell text",
            ),
            (
                "not run: the user was asked about it, and said this instead: \"wait\"",
                "you were asked, and said something else",
            ),
            (
                "not run: the one before it did not finish",
                "the one before it did not finish",
            ),
            ("skipped: interrupted", "interrupted"),
            ("could not find \"Send\" on screen", "could not find \"Send\" on screen"),
        ] {
            assert_eq!(came(&line("click 1 2", None, how)), Came::NotDone(told.into()), "{how}");
        }
        assert_eq!(came(&line("click 1 2", None, "ok")), Came::Done);
        assert_eq!(came(&line("click 1 2", None, "nothing changed")), Came::NothingChanged);
    }

    #[test]
    fn an_order_is_one_line_in_their_words() {
        let notes = order(" Open Notes\n and write ", End::Done);
        assert_eq!(asked(&notes), "Open Notes and write");
        assert_eq!(to_say_again(&notes), Some("Open Notes\n and write"));
        for (ended, told) in [(End::Failed, "Not understood"), (End::ByEsc, "Without words")] {
            let silent = order("", ended);
            assert_eq!((&*asked(&silent), to_say_again(&silent)), (told, None));
        }
        assert_eq!(ended(&order("What time is it?", End::Done)), "It answered you");
        let did = vec![line("press tab", None, "ok")];
        let done = Order {
            did,
            ..order("next tab", End::Done)
        };
        assert_eq!(ended(&done), "Done");
    }
}
