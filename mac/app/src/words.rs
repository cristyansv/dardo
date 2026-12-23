//! What the agent did, in words for the user: `click 712 116` is "Clicked".

use freefall_lines::drawing::{Drawing, Shape};
use freefall_lines::keys::joined;
use freefall_lines::{Command, Deed, Hold, Nth, Tab, Verb};

/// The user knows the beginning of a longer one.
const MAX_NAME: usize = 40;

/// `None`: the brain does it by itself, and the user hears of it otherwise.
pub fn did(line: &Command) -> Option<String> {
    let element = line.element().map_or("", |element| element.name());
    Some(match &line.verb {
        Verb::Say(_) | Verb::Done(_) | Verb::Note(_) | Verb::Task(_) => return None,
        Verb::Click { .. } => "Clicked".into(),
        Verb::Double(_) => "Double-clicked".into(),
        Verb::Drag { .. } => "Dragged".into(),
        Verb::Move(_) => "Moved the pointer".into(),
        Verb::Scroll { .. } => "Scrolled".into(),
        Verb::Type(text) | Verb::Use(_, Deed::Type(text)) => named("Typed", text),
        Verb::Press(keys) => format!("Pressed {}", joined(keys)),
        Verb::Hold(it) => format!("Held {}", held(*it)),
        Verb::Release(it) => format!("Let go of {}", it.map_or("everything", held)),
        Verb::Use(_, Deed::Press) => named("Clicked", element),
        Verb::Use(_, Deed::Focus) => named("Went to", element),
        Verb::Open(what) => format!("Opened {what}"),
        Verb::Tab(Tab::Named(name)) => named("Went to", name),
        Verb::Tab(Tab::OfTheTerminal(Nth::At(nth))) => format!("Went to tab {nth} of the terminal"),
        Verb::Tab(Tab::OfTheTerminal(Nth::Last)) => "Went to the last tab of the terminal".into(),
        Verb::Copy(_) => "Copied a picture".into(),
        Verb::Wait(_) => "Waited".into(),
        Verb::Inspect(_) => "Looked closer".into(),
        Verb::Point(_, label) => named("Pointed at", first([label, element, "it"])),
        Verb::Draw(drawing) => drew(drawing, element),
        Verb::Erase(_) => "Erased a drawing".into(),
        Verb::Clear => "Cleared the drawings".into(),
    })
}

fn held(it: Hold) -> &'static str {
    match it {
        Hold::Key(key) => key,
        Hold::Mouse(_) => "the mouse button",
    }
}

fn drew(drawing: &Drawing, element: &str) -> String {
    let did = match drawing.shape {
        Shape::Answer => return "Answered".into(),
        Shape::Box | Shape::Highlight => "Highlighted",
        Shape::Circle | Shape::Ellipse => "Circled",
        Shape::Arrow => "Drew an arrow",
        Shape::Label | Shape::Text | Shape::Card => "Wrote",
        Shape::Line | Shape::Stroke | Shape::Pen | Shape::Marker | Shape::Step(_) => "Drew",
    };
    named(did, first([&drawing.words, element, ""]))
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
    use freefall_lines::testing::{element, line_in, listed};

    use super::*;

    fn words(line: &str) -> Option<String> {
        let elements = listed([element("button", "Save"), element("button", "")]);
        did(&line_in(line, &elements))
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
            ("release all", "Let go of everything"),
            ("release mouse", "Let go of the mouse button"),
            ("open \"Notes\"", "Opened Notes"),
            ("tab \"Audio\"", "Went to \"Audio\""),
            ("tab 3", "Went to tab 3 of the terminal"),
            ("tab last", "Went to the last tab of the terminal"),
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
        assert_eq!(words("say \"Hello\""), None);
    }

    #[test]
    fn a_long_text_is_cut() {
        let told = words(&format!("type \"{}\"", "word ".repeat(30))).unwrap();
        assert_eq!(told, format!("Typed \"{}…\"", "word ".repeat(8).trim_end()));
    }
}
