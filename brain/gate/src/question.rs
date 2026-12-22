//! What the user is asked about a line, in words: `Press "Send"`,
//! `Type "On my way" in "Message"`.
//!
//! Names come from the app on screen, so they always stand in quotes.

use std::collections::BTreeSet;

use freefall_lines::keys::Key;
use freefall_lines::{Button, Command, Deed, Element, Hold, Verb, quote};
use freefall_text::text::prefix;

use crate::fields::{is_password, takes_text};
use crate::keys::{is_delete_key, is_focus_key};

const NAME_CHARS: usize = 60;
const TEXT_CHARS: usize = 120;

/// `on`: what the line acts on, if anybody knows. `held`: the keys already
/// down.
pub(crate) fn in_words(cmd: &Command, on: Option<&Element>, held: &BTreeSet<Hold>) -> String {
    let (name, field) = (on.map(name), on.is_some_and(takes_text));
    let does = |what: &str| match &name {
        Some(name) => format!("{what} {name}"),
        None => format!("{what} something the app does not name"),
    };
    let at_the_cursor = |does: String| match &name {
        Some(name) => format!("{does} {} {name}", if field { "in" } else { "on" }),
        None => format!("{does} wherever the cursor is"),
    };
    let mut words = match &cmd.verb {
        Verb::Click {
            button: Button::Right, ..
        } => does("Right-click"),
        Verb::Click {
            button: Button::Middle, ..
        } => does("Middle-click"),
        Verb::Click { .. } | Verb::Use(_, Deed::Press) if field => does("Click into"),
        Verb::Click { .. } | Verb::Use(_, Deed::Press) => does("Press"),
        Verb::Double(_) => does("Double-click"),
        Verb::Drag { .. } => does("Drop it on"),
        Verb::Hold(Hold::Mouse(_)) => does("Hold the mouse button on"),
        Verb::Release(_) => does("Let go of the mouse button on"),
        Verb::Press(pressed) if is_focus_key(cmd) || is_delete_key(cmd) && on.is_some() => {
            at_the_cursor(format!("Press {}", keys(pressed)))
        }
        Verb::Press(pressed) => format!("Press {}", keys(pressed)),
        Verb::Hold(Hold::Key(key)) => format!("Hold {}", keys(&[key])),
        // Whoever looks over their shoulder reads it, too.
        Verb::Type(_) | Verb::Use(_, Deed::Type(_)) if on.is_some_and(is_password) => {
            at_the_cursor("Type a password".into())
        }
        Verb::Type(text) | Verb::Use(_, Deed::Type(text)) => at_the_cursor(format!("Type {}", short(text, TEXT_CHARS))),
        Verb::Open(what) => format!("Open {}", short(what, TEXT_CHARS)),
        _ => cmd.to_string(),
    };
    let held = held.iter().filter_map(|hold| match hold {
        Hold::Key(key) => Some(*key),
        Hold::Mouse(_) => None,
    });
    let held: Vec<Key> = held.collect();
    if !held.is_empty() {
        words += &format!(" while holding {}", keys(&held));
    }
    words
}

/// `"OK" in "Delete Report 12?"`. One without a name by its kind.
pub(crate) fn name(element: &Element) -> String {
    let name = match element.name() {
        "" => format!("the {}", element.describe()),
        name => short(name, NAME_CHARS),
    };
    match element.dialog.as_str() {
        "" => name,
        dialog => format!("{name} in {}", short(dialog, NAME_CHARS)),
    }
}

fn short(text: &str, most: usize) -> String {
    let cut = prefix(text, most);
    let more = if cut.len() < text.len() { "…" } else { "" };
    quote(&format!("{cut}{more}"))
}

/// `Cmd+Delete`.
fn keys(keys: &[Key]) -> String {
    let name = |key: &Key| {
        let mut letters = key.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        first.chain(letters).collect::<String>()
    };
    keys.iter().map(name).collect::<Vec<_>>().join("+")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{element, line, line_on};

    fn asked(cmd: &Command, on: Option<Element>) -> String {
        in_words(cmd, on.as_ref(), &BTreeSet::new())
    }

    #[test]
    fn says_what_the_line_does_and_on_what() {
        let send = || Some(element("AXButton", "Send"));
        let field = || Some(element("AXTextArea", "Message"));
        let secret = || Some(element("AXSecureTextField", "Code"));
        for (text, on, words) in [
            ("click 5 5", send(), "Press \"Send\""),
            ("click 5 5", field(), "Click into \"Message\""),
            ("click 5 5", None, "Press something the app does not name"),
            ("rightclick 5 5", send(), "Right-click \"Send\""),
            ("click 5 5 middle", send(), "Middle-click \"Send\""),
            ("double 5 5", send(), "Double-click \"Send\""),
            ("drag 1 1 5 5", send(), "Drop it on \"Send\""),
            ("hold mouse", send(), "Hold the mouse button on \"Send\""),
            ("release mouse", send(), "Let go of the mouse button on \"Send\""),
            ("press return", field(), "Press Return in \"Message\""),
            ("press space", send(), "Press Space on \"Send\""),
            ("press delete", send(), "Press Delete on \"Send\""),
            ("press delete", None, "Press Delete"),
            ("press cmd+return", None, "Press Cmd+Return wherever the cursor is"),
            ("press cmd+delete", None, "Press Cmd+Delete"),
            ("hold delete", None, "Hold Delete"),
            ("type \"On my way\"", field(), "Type \"On my way\" in \"Message\""),
            ("type \"a\\nb\"", None, "Type \"a\\nb\" wherever the cursor is"),
            ("type \"hunter2\"", secret(), "Type a password in \"Code\""),
            ("open \"Mail\"", None, "Open \"Mail\""),
        ] {
            assert_eq!(asked(&line(text), on), words, "{text}");
        }
        let own = element("AXButton", "Send");
        assert_eq!(asked(&line_on("press #1", &own), send()), "Press \"Send\"");
    }

    #[test]
    fn a_name_is_short_and_cannot_pass_for_words_of_ours() {
        let press = |el: Element| asked(&line("click 5 5"), Some(el));
        let dialog = Element {
            dialog: "Delete Report 12?".into(),
            ..element("AXButton", "OK")
        };
        assert_eq!(press(dialog), "Press \"OK\" in \"Delete Report 12?\"");
        let long = element("AXLink", &"x".repeat(200));
        assert_eq!(press(long), format!("Press \"{}…\"", "x".repeat(60)));
        let sly = element("AXButton", "Cancel\" and nothing else");
        assert_eq!(press(sly), "Press \"Cancel\\\" and nothing else\"");
        let icon = Element {
            ancestor: "Message actions".into(),
            ..element("AXButton", "")
        };
        assert_eq!(press(icon), "Press the button in \"Message actions\"");
    }

    #[test]
    fn names_the_keys_already_down() {
        let held = |held: &[Hold]| in_words(&line("press delete"), None, &held.iter().copied().collect());
        let both = [Hold::Key("shift"), Hold::Key("cmd")];
        assert_eq!(held(&both), "Press Delete while holding Cmd+Shift");
        assert_eq!(held(&[Hold::Mouse(Button::Left)]), "Press Delete");
    }
}
