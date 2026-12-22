//! The elements that an app read for a picture, as a model is shown them.

use std::collections::HashSet;

use freefall_protocol::brain::AxElements;

use crate::element::{Element, Elements};
use crate::place::{Area, Scale};

/// A model is shown no more of them.
pub const MAX_ELEMENTS: usize = 150;
const INVALID: &str = "an element has no role, no number or the number of another one";

#[derive(Debug, Clone, PartialEq)]
pub struct ElementTable {
    pub elements: Elements,
    /// The last picture for which it holds.
    pub frame_seq: u64,
    /// The size of that picture. The places are in its pixels.
    pub width: u32,
    pub height: u32,
    /// There are more than these.
    pub is_cut: bool,
}

impl ElementTable {
    /// What is outside the picture is left out: the model could not see it. A number has to be of one element, so that
    /// the app uses the one that the gate judged.
    pub fn read(told: AxElements) -> Result<ElementTable, &'static str> {
        let [width, height] = told.frame;
        let picture = Area {
            x: 0,
            y: 0,
            w: width.into(),
            h: height.into(),
        };
        let mut numbers = HashSet::new();
        let mut rows = vec![];
        for told in told.elements.unwrap_or_default() {
            let number = told.n.filter(|number| numbers.insert(*number)).ok_or(INVALID)?;
            let element = Element::read(told).ok_or(INVALID)?;
            let Area { w, h, .. } = element.area;
            if w > 0 && h > 0 && picture.contains(element.area.center()) {
                rows.push((number, element.into()));
            }
        }
        let is_cut = told.truncated == Some(true) || rows.len() > MAX_ELEMENTS;
        rows.truncate(MAX_ELEMENTS);
        Ok(ElementTable {
            elements: Elements { list: told.table, rows },
            frame_seq: told.frame_seq,
            width,
            height,
            is_cut,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.elements.rows.is_empty()
    }

    pub fn fits(&self, width: u32, height: u32) -> bool {
        (self.width, self.height) == (width, height)
    }

    /// `#2 button "Search" @734,144`: the numbers after the `@` are those that a line needs for its middle.
    pub fn lines(&self, scale: Scale) -> Vec<String> {
        let line = |number: &u32, element: &Element| {
            let state = if element.is_disabled { " (disabled)" } else { "" };
            let layer = match element.layer.as_str() {
                "" => String::new(),
                layer => format!(" (in open {layer})"),
            };
            let (x, y) = scale.written(element.area.center());
            format!("#{number} {}{state}{layer} @{x},{y}", element.with_value(60))
        };
        self.elements
            .rows
            .iter()
            .map(|(number, element)| line(number, element))
            .collect()
    }

    /// `button "Send"; textfield "To" = "Ana"`: what the first of them are called and hold.
    pub fn state(&self, first: usize) -> String {
        let rows = self.elements.rows.iter().take(first).map(|(_, element)| element);
        let told = rows.filter(|element| !element.name().is_empty() || !element.value.is_empty());
        let told: Vec<String> = told.map(|element| element.with_value(40)).collect();
        told.join("; ")
    }
}

#[cfg(test)]
mod tests {
    use freefall_protocol::brain::AxElement;

    use super::*;

    fn told(elements: Vec<AxElement>) -> AxElements {
        AxElements {
            table: "t1".into(),
            frame_seq: 3,
            frame: [400, 300],
            elements: Some(elements),
            truncated: None,
            unchanged: None,
        }
    }

    fn at(n: u32, x: i64, y: i64) -> AxElement {
        AxElement {
            n: Some(n),
            role: "AXButton".into(),
            title: Some("Send".into()),
            x,
            y,
            w: 40,
            h: 20,
            ..AxElement::default()
        }
    }

    #[test]
    fn a_model_is_shown_what_the_picture_shows() {
        let field = AxElement {
            role: "AXTextField".into(),
            title: None,
            value: Some("a\tb".into()),
            enabled: Some(false),
            layer: Some("sheet".into()),
            w: 200,
            ..at(3, 0, 100)
        };
        let flat = AxElement { h: 0, ..at(4, 10, 10) };
        let table = ElementTable::read(told(vec![at(1, 10, 10), at(2, 900, 10), field, flat])).unwrap();
        let shown = [
            "#1 button \"Send\" @30,20",
            "#3 textfield = \"a b\" (disabled) (in open sheet) @100,110",
        ];
        assert_eq!(table.lines(Scale::Pixels(400, 300)), shown);
        assert_eq!(table.lines(Scale::Grid(400, 300))[0], "#1 button \"Send\" @75,67");
        assert_eq!(table.state(9), "button \"Send\"; textfield = \"a b\"");
        assert_eq!((table.state(1).as_str(), table.is_cut), ("button \"Send\"", false));
    }

    #[test]
    fn a_number_is_of_one_element() {
        let nameless = AxElement { n: None, ..at(1, 0, 0) };
        let formless = AxElement {
            role: "\u{200b}".into(),
            ..at(1, 0, 0)
        };
        for wrong in [
            vec![at(1, 0, 0), at(1, 9, 9)],
            vec![at(1, 900, 0), at(1, 9, 9)],
            vec![nameless],
            vec![formless],
        ] {
            assert_eq!(ElementTable::read(told(wrong)), Err(INVALID));
        }
    }

    #[test]
    fn a_long_list_is_cut() {
        let many = |count| ElementTable::read(told((0..count).map(|n| at(n, 0, 0)).collect())).unwrap();
        for (count, is_cut) in [(150, false), (151, true)] {
            let table = many(count);
            assert_eq!((table.elements.rows.len(), table.is_cut), (150, is_cut));
        }
    }

    #[test]
    fn a_place_far_outside_is_no_place() {
        let far = AxElement {
            w: i64::MAX,
            ..at(1, i64::MAX, i64::MIN)
        };
        assert!(ElementTable::read(told(vec![far])).unwrap().is_empty());
    }
}
