//! What the tests of everybody who reads lines share.

use crate::command::Command;
use crate::element::{Element, Elements};
use crate::grammar::Grammar;

/// What a line asks for, whatever the size of the picture.
pub fn line(text: &str) -> Command {
    line_in(text, &Elements::default())
}

pub fn line_in(text: &str, elements: &Elements) -> Command {
    let grammar = Grammar {
        elements: Some(elements),
        ..Grammar::default()
    };
    match grammar.read(text) {
        Some(Ok(command)) => command,
        other => panic!("{text:?} is not a line: {other:?}"),
    }
}

/// A line about `#1`, which is this element.
pub fn line_on(text: &str, element: &Element) -> Command {
    line_in(text, &listed([element.clone()]))
}

/// `element("AXButton", "Send")`.
pub fn element(role: &str, title: &str) -> Element {
    Element {
        role: role.into(),
        title: title.into(),
        ..Element::default()
    }
}

/// These elements as `#1`, `#2` and so on.
pub fn listed(elements: impl IntoIterator<Item = Element>) -> Elements {
    let rows = elements.into_iter().map(Into::into);
    Elements {
        list: "t1".into(),
        rows: (1..).zip(rows).collect(),
    }
}
