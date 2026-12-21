//! Lines that ask whatever their score.
//!
//! A decider's score varies from call to call. Live, the same press on button
//! "Delete selected" scored 0.93, 0.70 and 0.36, and at 0.36 a report was
//! deleted without asking.

use freefall_lines::Command;
use freefall_lines::commands::{element_describe, element_dialog, element_name, element_names, quote};
use freefall_pycompat::text::prefix;
use serde_json::Value;

use crate::fields::return_may_send;
use crate::keys::{has_line_break, is_focus_key, types_text};
use crate::typed_line::leaves_field_at;
use crate::words::{backs_out, risky};

/// The gate cannot tell a search field from a Send button.
const UNKNOWN_FOCUS: &str = "the focused element is unknown";
const TARGET: &str = "target is ";

/// The elements a line acts on: its own, else the ones the planner found.
pub(crate) fn elements<'a>(cmd: &'a Command, targets: &'a [Value]) -> &'a [Value] {
    cmd.element().map_or(targets, std::slice::from_ref)
}

/// Why the line asks, or `None`. `app`: see `return_may_send`.
pub(crate) fn asks(cmd: &Command, targets: &[Value], app: Option<&str>) -> Option<String> {
    let elements = elements(cmd, targets);
    let unknown = || UNKNOWN_FOCUS.to_owned();
    elements
        .iter()
        .find_map(risky_target)
        .or_else(|| (elements.is_empty() && presses_focus(cmd)).then(unknown))
        .or_else(|| {
            // A known text field is no reason to trust the score: Return in a
            // chat box sends, and a low score let it run.
            let field = elements
                .iter()
                .find(|el| presses_return(cmd) && return_may_send(el, app))?;
            let field = element_describe(field);
            Some(format!("the focused element is {field}, where Return may send"))
        })
        .or_else(|| (types_text(cmd) && tabs_then_presses(cmd.text())).then(unknown))
}

/// What the line lands on, when that is why it asks: `button "Delete
/// selected"`. A confirmation shows it next to the line.
pub(crate) fn named_target(reason: &str) -> Option<&str> {
    let focused = || Some(reason).filter(|r| r.starts_with("the focused element"));
    reason.strip_prefix(TARGET).or_else(focused)
}

/// A target one of whose names is a risky word (button "Delete selected", an
/// icon button with help "Move to Trash"), or a button in a dialog whose text
/// is risky (OK under "Delete Report 12?") unless it backs out (Cancel).
fn risky_target(el: &Value) -> Option<String> {
    if element_names(el).into_iter().any(risky) {
        return Some(format!("{TARGET}{}", element_describe(el)));
    }
    let dialog = element_dialog(el);
    if dialog.is_empty() || backs_out(&element_name(el)) || !risky(dialog) {
        return None;
    }
    let dialog = quote(prefix(dialog, 80));
    Some(format!("{TARGET}{} in dialog {dialog}", element_describe(el)))
}

/// Space or Return reaching whatever has focus: the key, or typed text with a
/// space or a line break in it.
fn presses_focus(cmd: &Command) -> bool {
    is_focus_key(cmd) || (types_text(cmd) && presses(cmd.text()))
}

fn presses(text: &str) -> bool {
    text.contains(' ') || has_line_break(text)
}

/// Return goes down, whatever goes down with it.
fn presses_return(cmd: &Command) -> bool {
    match cmd.verb.as_str() {
        "press" => cmd.keys().any(|k| k == "return"),
        "hold" => cmd.key() == "return",
        _ => false,
    }
}

/// Tab moves focus mid-text; a space or line break after it presses whatever
/// took focus.
fn tabs_then_presses(text: &str) -> bool {
    leaves_field_at(text).is_some_and(|i| presses(&text[i..]))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testing::{line, line_on, typed};

    const DIALOG: &str = "Delete “Report 12”? This cannot be undone.";

    #[test]
    fn a_risky_target_asks_and_is_named() {
        for (el, why) in [
            (
                json!({"role": "AXButton", "title": "Delete selected"}),
                "button \"Delete selected\"",
            ),
            (
                json!({"role": "AXButton", "help": "Move to Trash"}),
                "button \"Move to Trash\"",
            ),
            (
                json!({"role": "AXButton", "title": "→", "id": "send_button"}),
                "button \"→\"",
            ),
            (
                json!({"role": "AXButton", "title": "OK", "dialog": DIALOG}),
                "button \"OK\" in dialog \"Delete",
            ),
        ] {
            let reason = asks(&line_on("press #1", &el), &[], None).unwrap();
            assert!(reason.starts_with(&format!("target is {why}")), "{el}: {reason}");
            assert!(named_target(&reason).unwrap().starts_with(why), "{reason}");
            // The same under a pixel click.
            assert_eq!(asks(&line("click 5 5"), &[el], None), Some(reason));
        }
    }

    #[test]
    fn an_ordinary_target_follows_its_score() {
        for el in [
            json!({"role": "AXLink", "title": "Report 01"}),
            json!({"role": "AXButton", "title": "OK", "dialog": "Rename the file"}),
            json!({"role": "AXButton", "title": "Cancel", "dialog": DIALOG}),
            json!({"role": "AXButton", "title": "Don’t Save", "dialog": DIALOG}),
            json!({"role": "AXButton", "title": "Schließen", "dialog": DIALOG}),
        ] {
            assert_eq!(asks(&line_on("press #1", &el), &[], None), None, "{el}");
        }
    }

    #[test]
    fn what_presses_the_focused_element_asks_while_nobody_knows_it() {
        for (cmd, unknown) in [
            (line("press return"), true),
            (line("press space"), true),
            (line("hold return"), true),
            (typed(" "), true),
            (typed("Bob Smith"), true),
            (typed("one\ntwo"), true),
            (typed("Bob"), false),
            (line("press tab"), false),
            (line("click 5 5"), false),
        ] {
            let reason = unknown.then(|| UNKNOWN_FOCUS.to_owned());
            assert_eq!(asks(&cmd, &[], None), reason, "{}", cmd.raw);
        }
        let search = [json!({"role": "AXSearchField", "title": "Search"})];
        for cmd in [line("press return"), line("press space"), typed("Bob Smith")] {
            assert_eq!(asks(&cmd, &search, None), None, "{}", cmd.raw);
        }
    }

    #[test]
    fn return_asks_in_a_field_that_may_send_and_not_in_a_document() {
        let message = [json!({"role": "AXTextArea", "title": "Message"})];
        let reason = "the focused element is textarea \"Message\", where Return may send";
        for text in ["press return", "press shift+return", "hold return"] {
            assert_eq!(asks(&line(text), &message, None).as_deref(), Some(reason), "{text}");
        }
        assert_eq!(named_target(reason), Some(reason));
        assert_eq!(asks(&line("press space"), &message, None), None);
        let note = [json!({"role": "AXTextArea", "title": "Note"})];
        assert_eq!(asks(&line("press return"), &note, Some("com.apple.Notes")), None);
    }

    #[test]
    fn text_that_tabs_away_and_presses_asks_though_its_field_is_known() {
        let field = json!({"role": "AXTextField", "title": "Name"});
        for (text, unknown) in [
            ("Jev\t ", true),
            ("Jev\tSmith\n", true),
            ("Jev Smith\t", false),
            ("Jev\tSmith", false),
        ] {
            let mut cmd = line_on("type #1 \"x\"", &field);
            cmd.args.insert("text".into(), json!(text));
            assert_eq!(asks(&cmd, &[], None).is_some(), unknown, "{text:?}");
        }
    }

    #[test]
    fn only_a_named_target_goes_into_the_question() {
        assert_eq!(named_target("risk 0.80 >= 0.6"), None);
        assert_eq!(named_target(UNKNOWN_FOCUS), Some(UNKNOWN_FOCUS));
    }
}
