//! Lines that can do no harm, whatever words their target goes by.

use std::sync::Arc;

use freefall_lines::links::is_link;
use freefall_lines::settings::page_of;
use freefall_lines::{Command, Deed, Element, Verb};

use crate::fields::{only_writes, takes_text};
use crate::words::{self, risky};

/// `open` with that name shows what is there and changes nothing, whatever the
/// name says: a page of the web, the draft of a mail, or a page of the settings.
/// "shop/buy-mac" buys no Mac: that takes a click on the page.
pub(crate) fn opens_a_page(name: &str) -> bool {
    is_link(name) || page_of(name).is_some()
}

/// It writes words into a field, or presses a button that opens the place to
/// write an answer in, or the row of a page of the settings. `plain`: see
/// `return_may_send`.
pub(crate) fn is_harmless(cmd: &Command, elements: &[Arc<Element>], plain: bool) -> bool {
    let opens = |element: &Arc<Element>| answers(cmd, element) || shows_a_page(cmd, element);
    only_writes(cmd, elements, plain) || (!elements.is_empty() && elements.iter().all(opens))
}

/// Reply, Forward, Comment. It can send what is written there already: see
/// `Draft`.
pub(crate) fn answers(cmd: &Command, element: &Element) -> bool {
    presses(cmd, element) && goes_by(element, words::answers)
}

/// "Login Items" is no login.
fn shows_a_page(cmd: &Command, element: &Element) -> bool {
    presses(cmd, element) && goes_by(element, words::is_page)
}

/// One of its names is such a name, and no other is risky.
fn goes_by(element: &Element, is_such: impl Fn(&str) -> bool) -> bool {
    let names = element.names();
    names.iter().any(|name| is_such(name)) && names.into_iter().all(|name| is_such(name) || !risky(name))
}

/// A press and nothing else, on something that is no field and in no dialog
/// that is about something risky.
fn presses(cmd: &Command, element: &Element) -> bool {
    let presses = match &cmd.verb {
        Verb::Click { .. } | Verb::Double(_) | Verb::Use(_, Deed::Press) => true,
        Verb::Press(keys) => matches!(keys[..], ["return" | "space"]),
        _ => false,
    };
    presses && !takes_text(element) && !risky(&element.dialog)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{element, line, line_on};

    #[test]
    fn a_press_that_only_opens_something_does_no_harm() {
        let button = |name: &str| element("AXButton", name);
        let icon = Element {
            help: "Reply to the sender".into(),
            id: "reply_button".into(),
            ..button("")
        };
        let both = Element {
            help: "Reply and delete".into(),
            ..button("Reply")
        };
        for (text, el, harmless) in [
            ("click 5 5", button("Reply"), true),
            ("double 5 5", button("Forward"), true),
            ("press return", button("Reply"), true),
            ("press space", icon.clone(), true),
            ("click 5 5", icon, true),
            ("click 5 5", element("AXRow", "Login Items"), true),
            ("press cmd+return", button("Reply"), false),
            ("drag 1 1 5 5", button("Reply"), false),
            ("click 5 5", both, false),
            ("click 5 5", button("Send reply"), false),
            // Nobody knows what it does.
            ("click 5 5", button(""), false),
            ("press return", button("Notes"), false),
            ("press return", element("AXSecureTextField", "Reply"), false),
        ] {
            let elements = [Arc::new(el)];
            assert_eq!(
                is_harmless(&line(text), &elements, true),
                harmless,
                "{text} on {elements:?}"
            );
        }
        assert!(answers(&line_on("press #1", &button("Reply")), &button("Reply")));
        // Two that may take it: both have to be.
        let two = ["Reply", "Delete"].map(|name| Arc::new(button(name)));
        assert!(!is_harmless(&line("press return"), &two, true));
        assert!(!is_harmless(&line("click 5 5"), &[], true));
    }
}
