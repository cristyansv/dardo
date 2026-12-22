//! Lines that ask whatever their score.
//!
//! A decider's score varies from call to call. Live, the same press on button
//! "Delete selected" scored 0.93, 0.70 and 0.36, and at 0.36 a report was
//! deleted without asking.

use std::slice;
use std::sync::Arc;

use freefall_lines::{Command, Element, quote};
use freefall_text::text::prefix;

use crate::fields::{is_password, return_may_send};
use crate::words::{backs_out, risky};

/// Why a line asks, and what it would act on.
#[derive(Debug, PartialEq)]
pub(crate) struct Asks<'a> {
    pub why: String,
    pub on: &'a Arc<Element>,
}

/// The elements a line acts on: its own, else the ones the planner found.
pub(crate) fn elements<'a>(cmd: &'a Command, targets: &'a [Arc<Element>]) -> &'a [Arc<Element>] {
    cmd.target().map_or(targets, |own| slice::from_ref(&own.element))
}

/// `None`: the line follows its score. So does one that lands where nobody
/// knows: that is every line right after a click or a shortcut, and who is
/// asked about each of them learns to say yes. `plain`: see `return_may_send`.
pub(crate) fn asks<'a>(cmd: &'a Command, targets: &'a [Arc<Element>], plain: bool) -> Option<Asks<'a>> {
    let elements = elements(cmd, targets);
    let on = |on: &'a Arc<Element>, why: String| Asks { why, on };
    elements
        .iter()
        .find_map(|el| Some(on(el, risky_target(el)?)))
        .or_else(|| {
            // A known text field is no reason to trust the score: Return in a
            // chat box sends, and a low score let it run.
            let field = elements
                .iter()
                .find(|el| cmd.presses_return() && return_may_send(el, plain))?;
            let name = field.describe();
            Some(on(
                field,
                format!("the focused element is {name}, where Return may send"),
            ))
        })
        .or_else(|| {
            cmd.typed()?;
            let field = elements.iter().find(|el| is_password(el))?;
            Some(on(field, format!("types into {}", field.describe())))
        })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{element, line, line_on, typed};

    const DIALOG: &str = "Delete “Report 12”? This cannot be undone.";

    fn why(cmd: &Command, targets: &[Element]) -> Option<String> {
        let targets: Vec<Arc<Element>> = targets.iter().cloned().map(Arc::new).collect();
        Some(asks(cmd, &targets, true)?.why)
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
                on: &targets[1],
            };
            assert_eq!(asks(&line("click 5 5"), &targets, true), Some(expected));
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
    fn not_knowing_what_has_the_keys_is_no_reason_to_ask() {
        let search = [element("AXSearchField", "Search")];
        for cmd in [
            line("press return"),
            line("press space"),
            line("hold return"),
            typed(" "),
            typed("Bob Smith"),
            typed("one\ntwo"),
            // Whatever takes the keys after the Tab is pressed.
            typed("Bob\t "),
            typed("Bob\tSmith\n"),
        ] {
            assert_eq!(why(&cmd, &[]), None, "{cmd}");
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
        assert_eq!(why(&typed("one\ntwo"), &message).as_deref(), Some(reason));
        assert_eq!(why(&typed("one two"), &message), None);
        assert_eq!(why(&line("press space"), &message), None);
        let note = [Element {
            app: "com.apple.Notes".into(),
            ..element("AXTextArea", "Note")
        }];
        for cmd in [line("press return"), typed("one\ntwo")] {
            assert_eq!(why(&cmd, &note), None, "{cmd}");
        }
    }
}
