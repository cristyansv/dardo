//! A line on its way from the brain to the app that does it.

use freefall_protocol::brain::AxElement;
use freefall_protocol::{NotDone, WireCommand};

use crate::command::{Command, Verb};
use crate::element::{Element, Elements};
use crate::grammar::Grammar;
use crate::place::Scale;
use crate::reach::Reach;

/// The line as every app reads it, with pixels in a scroll, and how far that scroll goes for an app that can look at what
/// scrolls. `height`: that of the picture the line is about.
pub fn sent(command: &Command, height: u32) -> (String, Option<String>) {
    match &command.verb {
        Verb::Scroll { at, by } if !matches!(by, Reach::Pixels(..)) => {
            let (right, down) = by.pixels(height);
            let in_pixels = Verb::Scroll {
                at: *at,
                by: Reach::Pixels(right, down),
            };
            (in_pixels.to_string(), Some(by.to_string()))
        }
        _ => (command.to_string(), None),
    }
}

/// What the app has to do. `picture`: the width and height of the one that the numbers of the line are about, if the
/// app still has it. `element`: the one that the line names, as the app listed it.
///
/// The error is the one for the brain.
pub fn received(
    order: &WireCommand,
    picture: Option<(u32, u32)>,
    element: Option<&AxElement>,
    windows: bool,
) -> Result<Command, String> {
    let elements = order.element.as_ref().zip(element).and_then(|(named, element)| {
        let element = Element::read(element.clone())?;
        Some(Elements {
            list: named.table.clone(),
            rows: vec![(named.n, element.into())],
        })
    });
    let grammar = Grammar {
        scale: picture.map_or(Scale::Unknown, |(w, h)| Scale::Pixels(w.into(), h.into())),
        elements: elements.as_ref(),
        windows,
    };
    let mut command = match grammar.read(&order.line) {
        Some(Ok(command)) => command,
        Some(Err(rejected)) => return Err(NotDone::BadCommand.saying(rejected.reason)),
        None => return Err(NotDone::BadCommand.saying("unparsed")),
    };
    if let Verb::Scroll { by, .. } = &mut command.verb {
        // Words from a newer brain: the pixels say it too.
        let said = order.reach.as_deref().and_then(Reach::read);
        *by = said.unwrap_or_else(|| by.clone());
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use freefall_protocol::ElementRef;

    use super::*;
    use crate::testing::line;

    fn order(line: &str) -> WireCommand {
        WireCommand {
            cmd_id: "c_1".into(),
            line: line.into(),
            frame_seq: Some(1),
            mode: None,
            element: Some(ElementRef {
                table: "e1".into(),
                n: 3,
            }),
            ax_only: None,
            image: None,
            reach: None,
            sends: None,
        }
    }

    #[test]
    fn a_scroll_by_pages_is_in_pixels_too() {
        for (written, on_the_wire, reach) in [
            ("scroll 40 60 down", "scroll 40 60 0 560", Some("down")),
            ("scroll 40 60 up 2", "scroll 40 60 0 -1120", Some("up 2")),
            (r#"scroll 40 60 "a \"b\"""#, "scroll 40 60 0 560", Some(r#""a \"b\"""#)),
            ("scroll 40 60 0 300", "scroll 40 60 0 300", None),
            ("click 40 60", "click 40 60", None),
        ] {
            let command = line(written);
            let (sent, far) = sent(&command, 800);
            assert_eq!((&*sent, far.as_deref()), (on_the_wire, reach), "{written}");
            let order = |reach| WireCommand { reach, ..order(&sent) };
            let got = |reach| received(&order(reach), Some((200, 100)), None, false).unwrap().verb;
            assert_eq!(got(far), command.verb, "{written}");
            assert_eq!(got(Some("to the moon".into())), line(on_the_wire).verb, "{written}");
        }
    }

    #[test]
    fn a_line_names_only_the_element_it_came_with() {
        let save = AxElement {
            role: "AXButton".into(),
            title: Some("Save".into()),
            ..AxElement::default()
        };
        let read = |line: &str, element| received(&order(line), Some((200, 100)), element, false);
        let press = read("press #3", Some(&save)).unwrap();
        let target = press.target().unwrap();
        assert_eq!((&*target.list, target.number, target.element.name()), ("e1", 3, "Save"));
        for (line, element) in [
            ("press #2", Some(&save)),
            ("press #3", None),
            ("click 200 5", None),
            ("Hello", None),
        ] {
            assert!(read(line, element).unwrap_err().starts_with("bad_command: "), "{line}");
        }
    }
}
