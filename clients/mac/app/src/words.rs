//! What the agent did, in words for the user: `click 712 116` is "Clicked".

use freefall_lines::commands::element_name;
use freefall_lines::{Command, draw};

/// The user knows the beginning of a longer one.
const MAX_NAME: usize = 40;

/// `None`: the brain does it by itself, and the user hears of it otherwise.
pub fn did(line: &Command) -> Option<String> {
    let text = |name: &str| line.args.get(name).and_then(|text| text.as_str()).unwrap_or("");
    let element = line.element().map(element_name).unwrap_or_default();
    Some(match line.verb.as_str() {
        "say" | "done" | "note" | "task" => return None,
        "click" => "Clicked".into(),
        "double" => "Double-clicked".into(),
        "drag" => "Dragged".into(),
        "move" => "Moved the pointer".into(),
        "scroll" => "Scrolled".into(),
        "type" | "el_type" => named("Typed", line.text()),
        "press" => format!("Pressed {}", line.keys().collect::<Vec<_>>().join("+")),
        "hold" => format!("Held {}", line.key()),
        "release" => format!("Let go of {}", line.key()),
        "open" => format!("Opened {}", line.text()),
        "copy" => "Copied a picture".into(),
        "wait" => "Waited".into(),
        "inspect" => "Looked closer".into(),
        "el_press" => named("Clicked", &element),
        "el_focus" => named("Went to", &element),
        "point_at" | "el_point" => named("Pointed at", first([text("label"), &element, "it"])),
        "clear" => "Cleared the drawings".into(),
        verb if draw::is_any_draw_verb(verb) => {
            let did = match draw::base_verb(verb) {
                "box" | "highlight" => "Highlighted",
                "circle" | "ellipse" => "Circled",
                "arrow" => "Drew an arrow",
                "label" | "text" | "card" => "Wrote",
                "answer" => return Some("Answered".into()),
                "erase" => return Some("Erased a drawing".into()),
                _ => "Drew",
            };
            named(did, first([text("label"), text("text"), &element]))
        }
        _ => line.as_written().into(),
    })
}

fn first(names: [&str; 3]) -> &str {
    names.into_iter().find(|name| !name.is_empty()).unwrap_or("")
}

fn named(did: &str, what: &str) -> String {
    match what {
        "" | "it" => format!("{did} {what}").trim_end().into(),
        what => format!("{did} \"{}\"", short(what)),
    }
}

fn short(name: &str) -> String {
    match name.char_indices().nth(MAX_NAME) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name.into(),
    }
}

#[cfg(test)]
mod tests {
    use freefall_lines::commands::Elements;
    use freefall_lines::{Parsed, parse_line};
    use serde_json::json;

    use super::*;

    fn words(line: &str) -> Option<String> {
        let elements = Elements {
            table: "t1".into(),
            items: [
                (1, json!({"role": "button", "title": "Save"})),
                (2, json!({"role": "button"})),
            ]
            .into(),
        };
        match parse_line(line, None, None, 0, Some(&elements), false) {
            Some(Parsed::Command(command)) => did(&command),
            other => panic!("{line}: {other:?}"),
        }
    }

    #[test]
    fn a_line_is_told_as_what_was_done() {
        for (line, expected) in [
            ("click 712 116", "Clicked"),
            ("click #1", "Clicked \"Save\""),
            ("click #2", "Clicked"),
            ("focus #1", "Went to \"Save\""),
            ("type \"Jev\"", "Typed \"Jev\""),
            ("type #1 \"Jev\"", "Typed \"Jev\""),
            ("press cmd+shift+t", "Pressed cmd+shift+t"),
            ("hold shift", "Held shift"),
            ("release all", "Let go of all"),
            ("open \"Notes\"", "Opened Notes"),
            ("wait 300", "Waited"),
            ("point 10 20 \"the menu\"", "Pointed at \"the menu\""),
            ("point #1", "Pointed at \"Save\""),
            ("point #2", "Pointed at it"),
            ("circle 10 20 30", "Circled"),
            ("circle #1", "Circled \"Save\""),
            ("label 10 20 \"First this\"", "Wrote \"First this\""),
            ("answer \"Yes.\"", "Answered"),
            ("erase @one", "Erased a drawing"),
            ("clear", "Cleared the drawings"),
        ] {
            assert_eq!(words(line).as_deref(), Some(expected), "{line}");
        }
    }

    #[test]
    fn a_long_text_is_cut() {
        let told = words(&format!("type \"{}\"", "word ".repeat(30))).unwrap();
        assert_eq!(told, format!("Typed \"{}…\"", "word ".repeat(8).trim_end()));
    }

    #[test]
    fn whatever_a_model_can_write_has_words() {
        use freefall_lines::commands::{ELEMENT_VERBS, VERBS};
        // These become other verbs when they are read.
        let short_for_another = ["point", "focus", "ink"];
        let verbs = VERBS.iter().chain(ELEMENT_VERBS).chain(draw::SHAPES);
        for verb in verbs.filter(|verb| !short_for_another.contains(verb)) {
            let told = did(&Command::new(verb, Default::default(), "the line", 0));
            assert_ne!(told.as_deref(), Some("the line"), "{verb}");
        }
        assert_eq!(words("say \"Hello\""), None);
    }
}
