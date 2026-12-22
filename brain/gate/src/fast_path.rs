//! Lines that need no judgment: focusing, or one plain line typed into, an
//! ordinary named text field with nothing held down.
//!
//! Anything the name checks do not understand takes the normal path: a false
//! alarm here costs one question to the decider.

use freefall_lines::{Command, Deed, Element, Verb};
use freefall_text::text::digit_value;
use freefall_text::unicode::is_letter;

use crate::fields::is_plain_line;
use crate::keys::Held;
use crate::reading::normalize;
use crate::scripts::{Script, script};
use crate::words::{risky, sensitive};

/// A fast line goes to the client with `ax_only`. When the field refuses
/// keyboard focus the client answers this instead of clicking or typing at the
/// element's centre, and the line is assessed again without the fast path.
pub const AX_FOCUS_FAILED: &str = "ax_focus_failed";

const FIELD_ROLES: &[&str] = &["AXTextField", "AXSearchField"];

/// Why the line needs no question to the decider, or `None`.
pub(crate) fn allows(cmd: &Command, held: &Held) -> Option<String> {
    let (element, does) = match &cmd.verb {
        Verb::Use(target, Deed::Press) => (&target.element, "focuses"),
        Verb::Use(target, Deed::Type(text)) if is_plain_line(text) => (&target.element, "one line into"),
        _ => return None,
    };
    // A held key turns typing and presses into shortcuts.
    let safe = held.is_empty() && is_ordinary_field(element);
    safe.then(|| format!("{does} {}", element.describe()))
}

/// A named text field, not in a dialog, that asks for nothing sensitive.
fn is_ordinary_field(element: &Element) -> bool {
    // One without a name of its own goes by its ancestor's.
    let named = || !element.name().is_empty() && element.names().into_iter().all(is_ordinary_name);
    FIELD_ROLES.contains(&element.role.as_str()) && element.dialog.is_empty() && named()
}

/// A field name the word lists understand and that names nothing sensitive.
/// Not one with digits (one-time code boxes such as "Digit 1"), fewer than two
/// letters, a letter from a script the lists do not cover, or Latin mixed with
/// Cyrillic (Сard with a Cyrillic С).
fn is_ordinary_name(name: &str) -> bool {
    let read = normalize(name);
    if read.chars().any(|c| digit_value(c).is_some()) {
        return false;
    }
    let scripts: Option<Vec<Script>> = read.chars().filter(|&c| is_letter(c)).map(script).collect();
    let known = scripts.is_some_and(|scripts| {
        let mixed = scripts.contains(&Script::Latin) && scripts.contains(&Script::Cyrillic);
        scripts.len() >= 2 && !mixed
    });
    known && !risky(name) && !sensitive(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{element, line, line_on, typed, words};

    fn field(title: &str) -> Element {
        element("AXTextField", title)
    }

    #[test]
    fn focus_and_one_plain_line_into_an_ordinary_field_are_fast() {
        let none = Held::default();
        let fast = |cmd: &Command| allows(cmd, &none);
        assert_eq!(
            fast(&line_on("press #1", &field("Subject"))).unwrap(),
            "focuses textfield \"Subject\""
        );
        let typed_into = fast(&line_on("type #1 \"Jev and more\"", &field("Subject")));
        assert_eq!(typed_into.unwrap(), "one line into textfield \"Subject\"");
        for cmd in [
            line("click 40 18"),
            typed("Jev"),
            line_on("focus #1", &field("Subject")),
            line_on("press #1", &element("AXButton", "Subject")),
        ] {
            assert_eq!(fast(&cmd), None, "{cmd}");
        }
    }

    #[test]
    fn a_held_key_makes_shortcuts_of_the_text() {
        for key in ["cmd", "shift", "mouse"] {
            let held: Held = [key].into_iter().collect();
            assert_eq!(allows(&line_on("press #1", &field("Subject")), &held), None, "{key}");
        }
    }

    #[test]
    fn a_line_that_does_more_than_type_is_never_fast() {
        for text in [
            "one\ntwo",
            "one\rtwo",
            "a\u{2028}b",
            "Jev\tx",
            "Jev\x1b",
            "Jev\x19 x",
            "a\u{200b}b",
            "a\u{202e}b",
        ] {
            assert!(!is_plain_line(text), "{text:?}");
        }
        assert!(is_plain_line("Müller, 2 größte “Töne” 🎉"));
    }

    #[test]
    fn a_field_the_words_cannot_vouch_for_is_not_ordinary() {
        let with = |change: fn(&mut Element)| {
            let mut field = field("Subject");
            change(&mut field);
            field
        };
        assert!(is_ordinary_field(&field("Subject")));
        assert!(is_ordinary_field(&with(|el| el.placeholder = "Search".into())));
        for el in [
            field("Password"),
            with(|el| el.placeholder = "Your password".into()),
            with(|el| el.help = "Delete all".into()),
            with(|el| el.id = "send-box".into()),
            with(|el| el.dialog = "Rename the file".into()),
            with(|el| (el.title, el.ancestor) = (String::new(), "Search".into())),
            element("AXSecureTextField", "Subject"),
            // One typed letter can pick "Delete".
            element("AXComboBox", "Subject"),
            // Documents, terminals and editors.
            element("AXTextArea", "Subject"),
        ] {
            assert!(!is_ordinary_field(&el), "{el:?}");
        }
    }

    #[test]
    fn a_name_the_words_do_not_understand_is_not_ordinary() {
        for (name, ordinary) in [
            ("Search the web", true),
            ("Поиск", true),
            ("搜索", true),
            ("Search 2", false),
            ("Q", false),
            ("Αναζήτηση", false),
            ("Se\u{430}rch", false),
            ("Kartennummer", false),
            ("Mật khẩu", false),
        ] {
            assert_eq!(is_ordinary_name(name), ordinary, "{name}");
        }
    }

    #[test]
    fn every_name_is_as_ordinary_as_recorded() {
        for case in words()["texts"].as_array().unwrap() {
            let (name, said) = (case[0].as_str().unwrap(), case[1].as_u64().unwrap());
            assert_eq!(is_ordinary_name(name), said & 1 << 4 != 0, "{name:?}");
        }
    }
}
