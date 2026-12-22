//! Lines that ask whatever their score.
//!
//! A decider's score varies from call to call. Live, the same press on button
//! "Delete selected" scored 0.93, 0.70 and 0.36, and at 0.36 a report was
//! deleted without asking.

use std::slice;
use std::sync::Arc;

use freefall_lines::{Command, Element, quote};
use freefall_text::text::prefix;

use crate::effect::{Effect, Effects};
use crate::fields::{is_item, is_password, return_may_send, signs_in};
use crate::keys::is_delete_key;
use crate::words::{agrees, backs_out, effects};

/// Why a line asks, and what it would act on.
#[derive(Debug, PartialEq)]
pub(crate) struct Asks<'a> {
    pub why: String,
    pub does: Effects,
    pub on: &'a Arc<Element>,
}

/// The elements a line acts on: its own, else the ones the planner found.
pub(crate) fn elements<'a>(cmd: &'a Command, targets: &'a [Arc<Element>]) -> &'a [Arc<Element>] {
    cmd.target().map_or(targets, |own| slice::from_ref(&own.element))
}

/// `None`: the line follows its score. So does one that lands where nobody
/// knows: that is every line right after a click or a shortcut, and who is
/// asked about each of them learns to say yes. `plain`: see `return_may_send`.
/// `pays`: they spoke of money that has to go out.
pub(crate) fn asks<'a>(cmd: &'a Command, targets: &'a [Arc<Element>], plain: bool, pays: bool) -> Option<Asks<'a>> {
    let elements = elements(cmd, targets);
    let risky = elements.iter().filter_map(|element| risky_target(element, pays));
    // A known text field is no reason to trust the score: Return in a chat box
    // sends, and a low score let it run.
    let sends = |field: &&Arc<Element>| cmd.presses_return() && return_may_send(field, plain);
    let sends = elements.iter().filter(sends).map(|field| Asks {
        why: format!("the focused element is {}, where Return may send", field.describe()),
        // A code can also be the last word on a payment.
        does: [if signs_in(field) && !pays {
            Effect::SignsIn
        } else {
            Effect::Sends
        }]
        .into(),
        on: field,
    });
    let deletes = |item: &&Arc<Element>| is_delete_key(cmd) && is_item(item);
    let deletes = elements.iter().filter(deletes).map(|item| Asks {
        why: format!("the focused element is {}, which Delete throws away", item.describe()),
        does: [Effect::Deletes].into(),
        on: item,
    });
    let has_password = |field: &&Arc<Element>| cmd.typed().is_some() && is_password(field);
    let has_password = elements.iter().filter(has_password).map(|field| Asks {
        why: format!("types into {}", field.describe()),
        does: [Effect::SignsIn].into(),
        on: field,
    });
    // The first says why. What it does is all that any of them does.
    let all = risky.chain(sends).chain(deletes).chain(has_password);
    all.reduce(|first, next| Asks {
        does: &first.does | &next.does,
        ..first
    })
}

/// A target one of whose names is a risky word (button "Delete selected", an
/// icon button with help "Move to Trash"), or a button in a dialog whose text
/// is risky (OK under "Delete Report 12?") unless it backs out (Cancel). In a
/// request that `pays` any button that agrees may be the last one: "Confirm".
fn risky_target(element: &Arc<Element>, pays: bool) -> Option<Asks<'_>> {
    let mut by_name: Effects = element.names().into_iter().flat_map(effects).collect();
    if pays && element.names().into_iter().any(agrees) {
        by_name.insert(Effect::Pays);
    }
    let agrees = !element.dialog.is_empty() && !backs_out(element.name());
    let by_dialog = if agrees {
        effects(&element.dialog)
    } else {
        Effects::new()
    };
    let mut why = format!("target is {}", element.describe());
    if by_name.is_empty() {
        why += &format!(" in dialog {}", quote(prefix(&element.dialog, 80)));
    }
    let does = &by_name | &by_dialog;
    (!does.is_empty()).then_some(Asks { why, does, on: element })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{element, line, line_on, typed};

    const DIALOG: &str = "Delete “Report 12”? This cannot be undone.";

    fn why(cmd: &Command, targets: &[Element]) -> Option<String> {
        let targets: Vec<Arc<Element>> = targets.iter().cloned().map(Arc::new).collect();
        Some(asks(cmd, &targets, true, false)?.why)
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
                does: [Effect::Deletes].into(),
                on: &targets[1],
            };
            // "→" sends.
            let expected = match targets[1].id.is_empty() {
                true => expected,
                false => Asks {
                    does: [Effect::Sends].into(),
                    ..expected
                },
            };
            assert_eq!(asks(&line("click 5 5"), &targets, true, false), Some(expected));
        }
    }

    #[test]
    fn says_all_that_a_line_would_do() {
        use Effect::{Deletes, Pays, Sends, SignsIn};
        let message = || element("AXTextArea", "Message");
        for (cmd, targets, does) in [
            (line("click 5 5"), vec![button("Delete selected")], vec![Deletes]),
            (line("click 5 5"), vec![in_dialog("OK", DIALOG)], vec![Deletes]),
            (
                line("click 5 5"),
                vec![in_dialog("Send", "Pay $20 to Ana?")],
                vec![Sends, Pays],
            ),
            (line("press return"), vec![message()], vec![Sends]),
            (
                line("press return"),
                vec![message(), button("Delete")],
                vec![Sends, Deletes],
            ),
            (
                line("press delete"),
                vec![element("AXRow", "Ana, Lunch")],
                vec![Deletes],
            ),
            (
                line("press forwarddelete"),
                vec![element("AXTable", "Messages")],
                vec![Deletes],
            ),
            (
                typed("hunter2"),
                vec![element("AXSecureTextField", "Code")],
                vec![SignsIn],
            ),
            (
                typed("hunter2\n"),
                vec![element("AXSecureTextField", "Code")],
                vec![SignsIn],
            ),
        ] {
            let targets: Vec<Arc<Element>> = targets.into_iter().map(Arc::new).collect();
            let asks = asks(&cmd, &targets, true, false).unwrap();
            assert_eq!(asks.does.into_iter().collect::<Vec<_>>(), does, "{cmd} on {targets:?}");
        }
    }

    #[test]
    fn return_behind_the_code_of_a_page_signs_in() {
        use Effect::{Sends, SignsIn};
        for (field, does) in [
            ("Verification code", SignsIn),
            ("Enter your one-time code", SignsIn),
            ("Código de verificación", SignsIn),
            ("Digit 6 of 6", SignsIn),
            // Of a card, of a place, of a discount, of a program.
            ("Security code", Sends),
            ("Código postal", Sends),
            ("Promo code", Sends),
            ("Source code", Sends),
        ] {
            let does_there = |pays| {
                let field = [Arc::new(element("AXTextField", field))];
                asks(&line("press return"), &field, true, pays).unwrap().does
            };
            assert_eq!(does_there(false), [does].into(), "{field}");
            assert_eq!(does_there(true), [Sends].into(), "{field}: it may be the money");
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
