//! Lines that ask whatever their score.
//!
//! A decider's score varies from call to call. Live, the same press on button
//! "Delete selected" scored 0.93, 0.70 and 0.36, and at 0.36 a report was
//! deleted without asking.

use std::slice;
use std::sync::Arc;

use freefall_lines::{Command, Element, quote};
use freefall_text::text::prefix;

use crate::fields::return_may_send;
use crate::keys::{has_line_break, is_focus_key};
use crate::typed_line::leaves_field_at;
use crate::words::{backs_out, risky};

/// The gate cannot tell a search field from a Send button.
const UNKNOWN_FOCUS: &str = "the focused element is unknown";

/// Why a line asks, and what it would act on, if anybody knows.
#[derive(Debug, PartialEq)]
pub(crate) struct Asks<'a> {
    pub why: String,
    pub on: Option<&'a Arc<Element>>,
}

/// The elements a line acts on: its own, else the ones the planner found.
pub(crate) fn elements<'a>(cmd: &'a Command, targets: &'a [Arc<Element>]) -> &'a [Arc<Element>] {
    cmd.target().map_or(targets, |own| slice::from_ref(&own.element))
}

/// `None`: the line follows its score. `app`: see `return_may_send`.
pub(crate) fn asks<'a>(cmd: &'a Command, targets: &'a [Arc<Element>], app: Option<&str>) -> Option<Asks<'a>> {
    let elements = elements(cmd, targets);
    let on = |el: &'a Arc<Element>, why: String| Asks { why, on: Some(el) };
    let unknown = || Asks {
        why: UNKNOWN_FOCUS.to_owned(),
        on: None,
    };
    elements
        .iter()
        .find_map(|el| Some(on(el, risky_target(el)?)))
        .or_else(|| (elements.is_empty() && presses_focus(cmd)).then(unknown))
        .or_else(|| {
            // A known text field is no reason to trust the score: Return in a
            // chat box sends, and a low score let it run.
            let field = elements
                .iter()
                .find(|el| presses_return(cmd) && return_may_send(el, app))?;
            let name = field.describe();
            Some(on(
                field,
                format!("the focused element is {name}, where Return may send"),
            ))
        })
        .or_else(|| cmd.typed().is_some_and(tabs_then_presses).then(unknown))
}

/// A target one of whose names is a risky word (button "Delete selected", an
/// icon button with help "Move to Trash"), or a button in a dialog whose text
/// is risky (OK under "Delete Report 12?") unless it backs out (Cancel).
fn risky_target(element: &Element) -> Option<String> {
    if element.names().into_iter().any(risky) {
        return Some(format!("target is {}", element.describe()));
    }
    if element.dialog.is_empty() || backs_out(element.name()) || !risky(&element.dialog) {
        return None;
    }
    let dialog = quote(prefix(&element.dialog, 80));
    Some(format!("target is {} in dialog {dialog}", element.describe()))
}

/// Space or Return reaching whatever has focus: the key, or typed text with a
/// space or a line break in it.
fn presses_focus(cmd: &Command) -> bool {
    is_focus_key(cmd) || cmd.typed().is_some_and(presses)
}

fn presses(text: &str) -> bool {
    text.contains(' ') || has_line_break(text)
}

/// Return goes down, whatever goes down with it.
fn presses_return(cmd: &Command) -> bool {
    cmd.keys().contains(&"return")
}

/// Tab moves focus mid-text; a space or line break after it presses whatever
/// took focus.
fn tabs_then_presses(text: &str) -> bool {
    leaves_field_at(text).is_some_and(|i| presses(&text[i..]))
}

#[cfg(test)]
mod tests {
    use freefall_lines::{Deed, Verb};

    use super::*;
    use crate::testing::{element, line, line_on, typed};

    const DIALOG: &str = "Delete “Report 12”? This cannot be undone.";

    /// Why, when nobody knows whether the app is a document.
    fn why(cmd: &Command, targets: &[Element]) -> Option<String> {
        let targets: Vec<Arc<Element>> = targets.iter().cloned().map(Arc::new).collect();
        Some(asks(cmd, &targets, None)?.why)
    }

    fn button(title: &str) -> Element {
        element("AXButton", title)
    }

    fn in_dialog(title: &str, dialog: &str) -> Element {
        Element {
            dialog: dialog.into(),
            ..button(title)
        }
    }

    #[test]
    fn a_risky_target_asks_and_is_named() {
        let trash = Element {
            help: "Move to Trash".into(),
            ..button("")
        };
        let arrow = Element {
            id: "send_button".into(),
            ..button("→")
        };
        for (el, name) in [
            (button("Delete selected"), "button \"Delete selected\""),
            (trash, "button \"Move to Trash\""),
            (arrow, "button \"→\""),
            (in_dialog("OK", DIALOG), "button \"OK\" in dialog \"Delete"),
        ] {
            let reason = why(&line_on("press #1", &el), &[]).unwrap();
            assert!(reason.starts_with(&format!("target is {name}")), "{el:?}: {reason}");
            // The same under a pixel click, and behind an ordinary one.
            let targets = [element("AXTextField", "To"), el].map(Arc::new);
            let expected = Asks {
                why: reason,
                on: Some(&targets[1]),
            };
            assert_eq!(asks(&line("click 5 5"), &targets, None), Some(expected));
        }
    }

    #[test]
    fn an_ordinary_target_follows_its_score() {
        for el in [
            element("AXLink", "Report 01"),
            in_dialog("OK", "Rename the file"),
            in_dialog("Cancel", DIALOG),
            in_dialog("Don’t Save", DIALOG),
            in_dialog("Schließen", DIALOG),
        ] {
            assert_eq!(why(&line_on("press #1", &el), &[]), None, "{el:?}");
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
            assert_eq!(why(&cmd, &[]), reason, "{cmd}");
        }
        let search = [element("AXSearchField", "Search")];
        for cmd in [line("press return"), line("press space"), typed("Bob Smith")] {
            assert_eq!(why(&cmd, &search), None, "{cmd}");
        }
    }

    #[test]
    fn return_asks_in_a_field_that_may_send_and_not_in_a_document() {
        let message = [element("AXTextArea", "Message")];
        let reason = "the focused element is textarea \"Message\", where Return may send";
        for text in ["press return", "press shift+return", "hold return"] {
            assert_eq!(why(&line(text), &message).as_deref(), Some(reason), "{text}");
        }
        assert_eq!(why(&line("press space"), &message), None);
        let note = [Arc::new(element("AXTextArea", "Note"))];
        assert_eq!(asks(&line("press return"), &note, Some("com.apple.Notes")), None);
    }

    #[test]
    fn text_that_tabs_away_and_presses_asks_though_its_field_is_known() {
        let field = element("AXTextField", "Name");
        for (text, unknown) in [
            ("Jev\t ", true),
            ("Jev\tSmith\n", true),
            ("Jev Smith\t", false),
            ("Jev\tSmith", false),
        ] {
            let own = line_on("press #1", &field).target().unwrap().clone();
            let cmd = Command::new(Verb::Use(own, Deed::Type(text.into())));
            assert_eq!(why(&cmd, &[]).is_some(), unknown, "{text:?}");
        }
    }
}
