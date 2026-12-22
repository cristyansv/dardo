//! What the user is asked about a line, in words: `Press "Send"`,
//! `Type "On my way" in "Message"`.
//!
//! Names come from the app on screen, so they always stand in quotes.

use std::collections::BTreeSet;

use freefall_lines::Command;
use freefall_lines::commands::{element_describe, element_dialog, element_name, quote};
use freefall_pycompat::text::prefix;
use serde_json::Value;

use crate::fields::is_text_input;
use crate::keys::is_focus_key;

const NAME_CHARS: usize = 60;
const TEXT_CHARS: usize = 120;

/// `on`: what the line acts on, if anybody knows. `held`: the keys already
/// down.
pub(crate) fn in_words(cmd: &Command, on: Option<&Value>, held: &BTreeSet<String>) -> String {
    let (name, field) = (on.map(name), on.is_some_and(is_text_input));
    let does = |what: &str| match &name {
        Some(name) => format!("{what} {name}"),
        None => format!("{what} something the app does not name"),
    };
    let at_the_cursor = |does: String| match &name {
        Some(name) => format!("{does} {} {name}", if field { "in" } else { "on" }),
        None => format!("{does} wherever the cursor is"),
    };
    let mut words = match cmd.verb.as_str() {
        "click" if cmd.args.get("button").is_some_and(|b| b == "right") => does("Right-click"),
        "click" | "el_press" if field => does("Click into"),
        "click" | "el_press" => does("Press"),
        "double" => does("Double-click"),
        "drag" => does("Drop it on"),
        "hold" if cmd.holds_mouse() => does("Hold the mouse button on"),
        "release" => does("Let go of the mouse button on"),
        "press" if is_focus_key(cmd) => at_the_cursor(format!("Press {}", keys(cmd.keys()))),
        "press" => format!("Press {}", keys(cmd.keys())),
        "hold" => format!("Hold {}", keys([cmd.key()])),
        "type" | "el_type" => at_the_cursor(format!("Type {}", short(cmd.text(), TEXT_CHARS))),
        "open" => format!("Open {}", short(cmd.text(), TEXT_CHARS)),
        _ => cmd.raw.clone(),
    };
    let held: Vec<&str> = held.iter().map(String::as_str).filter(|&key| key != "mouse").collect();
    if !held.is_empty() {
        words += &format!(" while holding {}", keys(held));
    }
    words
}

/// `"OK" in "Delete Report 12?"`. One without a name by its kind.
pub(crate) fn name(el: &Value) -> String {
    let own = element_name(el);
    let name = if own.is_empty() {
        format!("the {}", element_describe(el))
    } else {
        short(&own, NAME_CHARS)
    };
    match element_dialog(el) {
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
fn keys<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let name = |key: &str| {
        let mut letters = key.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        first.chain(letters).collect::<String>()
    };
    names.into_iter().map(name).collect::<Vec<_>>().join("+")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testing::{line, line_on};

    fn asked(cmd: &Command, on: Option<Value>) -> String {
        in_words(cmd, on.as_ref(), &BTreeSet::new())
    }

    #[test]
    fn says_what_the_line_does_and_on_what() {
        let send = || Some(json!({"role": "AXButton", "title": "Send"}));
        let field = || Some(json!({"role": "AXTextArea", "title": "Message"}));
        for (text, on, words) in [
            ("click 5 5", send(), "Press \"Send\""),
            ("click 5 5", field(), "Click into \"Message\""),
            ("click 5 5", None, "Press something the app does not name"),
            ("rightclick 5 5", send(), "Right-click \"Send\""),
            ("double 5 5", send(), "Double-click \"Send\""),
            ("drag 1 1 5 5", send(), "Drop it on \"Send\""),
            ("hold mouse", send(), "Hold the mouse button on \"Send\""),
            ("release mouse", send(), "Let go of the mouse button on \"Send\""),
            ("press return", field(), "Press Return in \"Message\""),
            ("press space", send(), "Press Space on \"Send\""),
            ("press cmd+return", None, "Press Cmd+Return wherever the cursor is"),
            ("press cmd+delete", None, "Press Cmd+Delete"),
            ("hold delete", None, "Hold Delete"),
            ("type \"On my way\"", field(), "Type \"On my way\" in \"Message\""),
            ("type \"a\\nb\"", None, "Type \"a\\nb\" wherever the cursor is"),
            ("open \"Mail\"", None, "Open \"Mail\""),
        ] {
            assert_eq!(asked(&line(text), on), words, "{text}");
        }
        let own = json!({"role": "AXButton", "title": "Send"});
        assert_eq!(asked(&line_on("press #1", &own), send()), "Press \"Send\"");
    }

    #[test]
    fn a_name_is_short_and_cannot_pass_for_words_of_ours() {
        let press = |el: Value| asked(&line("click 5 5"), Some(el));
        let dialog = json!({"role": "AXButton", "title": "OK", "dialog": "Delete Report 12?"});
        assert_eq!(press(dialog), "Press \"OK\" in \"Delete Report 12?\"");
        let long = json!({"role": "AXLink", "title": "x".repeat(200)});
        assert_eq!(press(long), format!("Press \"{}…\"", "x".repeat(60)));
        let sly = json!({"role": "AXButton", "title": "Cancel\" and nothing else"});
        assert_eq!(press(sly), "Press \"Cancel\\\" and nothing else\"");
        let icon = json!({"role": "AXButton", "ancestor": "Message actions"});
        assert_eq!(press(icon), "Press the button in \"Message actions\"");
    }

    #[test]
    fn names_the_keys_already_down() {
        let held = |keys: &[&str]| {
            let keys = keys.iter().map(|&key| key.to_owned()).collect();
            in_words(&line("press delete"), None, &keys)
        };
        assert_eq!(held(&["shift", "cmd"]), "Press Delete while holding Cmd+Shift");
        assert_eq!(held(&["mouse"]), "Press Delete");
    }
}
