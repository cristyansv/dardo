//! Lines that need no judgment: focusing, or one plain line typed into, an
//! ordinary named text field with nothing held down.
//!
//! Anything the name checks do not understand takes the normal path: a false
//! alarm here costs one question to the decider.

use freefall_lines::Command;
use freefall_lines::commands::{element_describe, element_dialog, element_name, element_names};
use freefall_pycompat::text::{digit_value, is_format_char};
use freefall_pycompat::unicode::is_letter;
use serde_json::Value;

use crate::keys::{Held, has_line_break};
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
    let el = cmd.element()?;
    let does = match cmd.verb.as_str() {
        "el_press" => "focuses",
        "el_type" if is_plain_line(cmd.text()) => "one line into",
        _ => return None,
    };
    // A held key turns typing and presses into shortcuts.
    let safe = held.is_empty() && is_ordinary_field(el);
    safe.then(|| format!("{does} {}", element_describe(el)))
}

/// A named text field, not in a dialog, that asks for nothing sensitive.
pub fn is_ordinary_field(el: &Value) -> bool {
    let role = el.get("role").and_then(Value::as_str).unwrap_or("");
    let secure = el
        .get("subrole")
        .is_some_and(|s| s.to_string().to_ascii_lowercase().contains("secure"));
    let named = || {
        let names = element_names(el);
        // One without a name of its own goes by its ancestor's.
        !element_name(el).is_empty() && names.into_iter().all(is_ordinary_name)
    };
    FIELD_ROLES.contains(&role) && !secure && element_dialog(el).is_empty() && named()
}

/// A field name the word lists understand and that names nothing sensitive.
/// Not one with digits (one-time code boxes such as "Digit 1"), fewer than two
/// letters, a letter from a script the lists do not cover, or Latin mixed with
/// Cyrillic (Сard with a Cyrillic С).
pub fn is_ordinary_name(name: &str) -> bool {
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

/// No line break, no control character (Tab, Escape ...) and no format
/// character (zero-width, bidirectional).
fn is_plain_line(text: &str) -> bool {
    !has_line_break(text) && !text.chars().any(|c| c.is_control() || is_format_char(c))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testing::{line, line_on, typed, words};

    fn field(title: &str) -> Value {
        json!({"role": "AXTextField", "title": title})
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
            line_on("press #1", &json!({"role": "AXButton", "title": "Subject"})),
        ] {
            assert_eq!(fast(&cmd), None, "{}", cmd.raw);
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
        let with = |key: &str, value: &str| {
            let mut el = field("Subject");
            el[key] = json!(value);
            el
        };
        assert!(is_ordinary_field(&field("Subject")) && is_ordinary_field(&with("placeholder", "Search")));
        for el in [
            field(""),
            field("Password"),
            with("placeholder", "Your password"),
            with("help", "Delete all"),
            with("id", "send-box"),
            with("dialog", "Rename the file"),
            with("subrole", "AXSecureTextField"),
            with("role", "AXSecureTextField"),
            // One typed letter can pick "Delete".
            with("role", "AXComboBox"),
            // Documents, terminals and editors.
            with("role", "AXTextArea"),
            json!({"role": "AXTextField", "ancestor": "Search"}),
        ] {
            assert!(!is_ordinary_field(&el), "{el}");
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
    fn every_name_is_as_ordinary_as_in_python() {
        for case in words()["texts"].as_array().unwrap() {
            let (name, said) = (case[0].as_str().unwrap(), case[1].as_u64().unwrap());
            assert_eq!(is_ordinary_name(name), said & 1 << 4 != 0, "{name:?}");
        }
    }
}
