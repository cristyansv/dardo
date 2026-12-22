//! What the brain was shown: the lines it writes name pixels and elements of
//! that, not of what the screen shows by then.

use std::collections::VecDeque;

use freefall_protocol::ElementRef;
use freefall_protocol::brain::{AxElement, AxElements};

use crate::plan::Mapping;

/// More than the brain can still write lines about.
const PICTURES: usize = 16;
const TABLES: usize = 8;

#[derive(Default)]
pub struct Shown {
    pictures: VecDeque<(u32, Mapping)>,
    tables: VecDeque<Table>,
    /// So many tables, by now.
    count: u32,
}

struct Table {
    name: String,
    size: [u32; 2],
    rows: Vec<AxElement>,
}

impl Shown {
    /// The number of a new picture.
    pub fn picture(&mut self, mapping: Mapping) -> u32 {
        let number = self.pictures.back().map_or(1, |(last, _)| last + 1);
        keep(&mut self.pictures, (number, mapping), PICTURES);
        number
    }

    pub fn last(&self) -> Option<Mapping> {
        self.pictures.back().map(|(_, mapping)| *mapping)
    }

    pub fn find(&self, number: u32) -> Option<&Mapping> {
        let (_, mapping) = self.pictures.iter().find(|(known, _)| *known == number)?;
        Some(mapping)
    }

    /// What the brain is told of the elements in the last picture.
    pub fn table(&mut self, (rows, cut): (Vec<AxElement>, bool)) -> Option<AxElements> {
        let (number, Mapping { frame: size, .. }) = *self.pictures.back()?;
        let mut news = AxElements {
            table: String::new(),
            frame_seq: number.into(),
            frame: size,
            elements: None,
            truncated: None,
            unchanged: None,
        };
        if let Some(last) = self.tables.back().filter(|last| last.size == size && last.rows == rows) {
            news.table.clone_from(&last.name);
            news.unchanged = Some(true);
            return Some(news);
        }
        self.count += 1;
        news.table = format!("t{}", self.count);
        news.elements = Some(rows.clone());
        news.truncated = cut.then_some(true);
        let name = news.table.clone();
        keep(&mut self.tables, Table { name, size, rows }, TABLES);
        Some(news)
    }

    pub fn row(&self, element: &ElementRef) -> Option<&AxElement> {
        let table = self.tables.iter().find(|table| table.name == element.table)?;
        table.rows.iter().find(|row| row.n == Some(element.n))
    }
}

fn keep<T>(all: &mut VecDeque<T>, new: T, most: usize) {
    all.push_back(new);
    if all.len() > most {
        all.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32) -> Mapping {
        Mapping {
            region: [0.0, 0.0, 640.0, 400.0],
            frame: [width, 800],
        }
    }

    fn button(title: &str) -> (Vec<AxElement>, bool) {
        let row = AxElement {
            n: Some(1),
            title: Some(title.into()),
            ..AxElement::default()
        };
        (vec![row], false)
    }

    #[test]
    fn a_line_finds_the_picture_it_was_written_for() {
        let mut shown = Shown::default();
        assert_eq!((shown.last(), shown.find(1)), (None, None));
        assert_eq!([shown.picture(picture(1)), shown.picture(picture(2))], [1, 2]);
        assert_eq!(shown.find(1), Some(&picture(1)));
        assert_eq!(shown.last(), Some(picture(2)));
        for width in 3..=17 {
            shown.picture(picture(width));
        }
        assert_eq!((shown.find(1), shown.find(2)), (None, Some(&picture(2))));
    }

    #[test]
    fn the_same_elements_are_told_once() {
        let mut shown = Shown::default();
        assert_eq!(shown.table(button("Save")), None, "elements of no picture");
        let mut told = |width, elements| {
            shown.picture(picture(width));
            let news = shown.table(elements).unwrap();
            let is_told = news.elements.is_some();
            assert_ne!(is_told, news.unchanged == Some(true));
            (news.table, news.frame_seq, is_told)
        };
        assert_eq!(told(9, button("Save")), ("t1".into(), 1, true));
        assert_eq!(told(9, button("Save")), ("t1".into(), 2, false));
        assert_eq!(told(9, button("Send")), ("t2".into(), 3, true));
        // Elsewhere in a picture of another size.
        assert_eq!(told(8, button("Send")), ("t3".into(), 4, true));
    }

    #[test]
    fn a_line_finds_the_element_it_names() {
        let mut shown = Shown::default();
        shown.picture(picture(9));
        shown.table(button("Save"));
        shown.table(button("Send"));
        let title = |table: &str, n| {
            let element = ElementRef { table: table.into(), n };
            shown.row(&element).and_then(|row| row.title.clone())
        };
        assert_eq!(title("t1", 1), Some("Save".into()));
        assert_eq!(title("t2", 1), Some("Send".into()));
        assert_eq!((title("t3", 1), title("t1", 2)), (None, None));
    }
}
