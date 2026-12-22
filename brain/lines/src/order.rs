//! A line on its way back from the brain to the app that does it.

use freefall_protocol::WireCommand;
use freefall_protocol::brain::AxElement;

use crate::command::Command;
use crate::element::{Element, Elements};
use crate::grammar::Grammar;
use crate::place::Scale;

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
    match grammar.read(&order.line) {
        Some(Ok(command)) => Ok(command),
        Some(Err(rejected)) => Err(format!("bad_command: {}", rejected.reason)),
        None => Err("bad_command: unparsed".into()),
    }
}

#[cfg(test)]
mod tests {
    use freefall_protocol::ElementRef;

    use super::*;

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
