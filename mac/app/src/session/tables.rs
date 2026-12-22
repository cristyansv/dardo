//! The numbered elements of the app it works in, as the brain knows them: a
//! line names one by its table and its number.

use std::collections::VecDeque;

use freefall_eyes::{Row, Table};
use freefall_protocol::ElementRef;
use freefall_protocol::brain::AxElements;
use freefall_system::Mapping;

/// More than come while a model writes its lines: each is about the one that
/// the model saw.
const KEPT: usize = 32;

#[derive(Default)]
pub struct Tables {
    last: u32,
    kept: VecDeque<Kept>,
}

struct Kept {
    name: String,
    size: [u32; 2],
    rows: Vec<Row>,
}

impl Tables {
    /// Read for the picture with that number. What the brain is told of it.
    pub fn add(&mut self, table: Table, picture: Mapping, number: u32) -> AxElements {
        let Table { rows, cut } = table;
        let size = [picture.width, picture.height];
        let mut news = AxElements {
            table: String::new(),
            frame_seq: number.into(),
            frame: size,
            elements: None,
            truncated: None,
            unchanged: None,
        };
        if let Some(last) = self
            .kept
            .back_mut()
            .filter(|last| last.size == size && looks_same(&last.rows, &rows))
        {
            news.table.clone_from(&last.name);
            news.unchanged = Some(true);
            // An app may have made the same elements anew.
            last.rows = rows;
            return news;
        }
        self.last += 1;
        news.table = format!("e{}", self.last);
        news.elements = Some(rows.iter().map(|row| row.info.clone()).collect());
        news.truncated = cut.then_some(true);
        self.kept.push_back(Kept {
            name: news.table.clone(),
            size,
            rows,
        });
        if self.kept.len() > KEPT {
            self.kept.pop_front();
        }
        news
    }

    pub fn find(&self, element: &ElementRef) -> Option<&Row> {
        let table = self.kept.iter().find(|table| table.name == element.table)?;
        table.rows.iter().find(|row| row.info.n == Some(element.n))
    }
}

fn looks_same(some: &[Row], others: &[Row]) -> bool {
    some.iter().map(|row| &row.info).eq(others.iter().map(|row| &row.info))
}

#[cfg(test)]
mod tests {
    use freefall_protocol::brain::AxElement;
    use freefall_system::testing::FakeElement;
    use freefall_system::{Facts, Handle, Rect};

    use super::*;

    fn picture(width: u32) -> Mapping {
        Mapping {
            width,
            height: 100,
            display: 1,
            area: Rect::new(0.0, 0.0, 200.0, 100.0),
        }
    }

    fn row(n: u32, title: &str, element: Handle) -> Row {
        Row {
            info: AxElement {
                n: Some(n),
                role: "AXButton".into(),
                title: Some(title.into()),
                ..AxElement::default()
            },
            element,
            facts: Facts::default(),
        }
    }

    fn table(titles: &[&str]) -> Table {
        let rows = (1..)
            .zip(titles)
            .map(|(n, title)| row(n, title, FakeElement::new("AXButton")));
        Table {
            rows: rows.collect(),
            cut: false,
        }
    }

    fn named(table: &str, n: u32) -> ElementRef {
        ElementRef { table: table.into(), n }
    }

    #[test]
    fn the_brain_gets_a_table_once() {
        let mut tables = Tables::default();
        let news = tables.add(table(&["Save", "Send"]), picture(200), 4);
        assert_eq!((&*news.table, news.frame_seq, news.frame), ("e1", 4, [200, 100]));
        assert_eq!(news.elements.unwrap().len(), 2);
        let again = tables.add(table(&["Save", "Send"]), picture(200), 5);
        assert_eq!((&*again.table, again.unchanged, again.frame_seq), ("e1", Some(true), 5));
        assert!(again.elements.is_none());
        // In another size its places are others.
        assert_eq!(tables.add(table(&["Save", "Send"]), picture(100), 6).table, "e2");
        let cut = Table {
            cut: true,
            ..table(&["Save"])
        };
        assert_eq!(tables.add(cut, picture(100), 7).truncated, Some(true));
    }

    #[test]
    fn an_element_is_the_one_the_app_has_now() {
        let mut tables = Tables::default();
        let (before, now): (Handle, Handle) = (FakeElement::new("AXButton"), FakeElement::new("AXButton"));
        for element in [before, now.clone()] {
            let rows = vec![row(1, "Save", element)];
            tables.add(Table { rows, cut: false }, picture(200), 1);
        }
        assert!(tables.find(&named("e1", 1)).unwrap().element.is(&*now));
        assert!(tables.find(&named("e1", 2)).is_none() && tables.find(&named("e9", 1)).is_none());
    }

    #[test]
    fn the_oldest_tables_go() {
        let mut tables = Tables::default();
        for n in 1..=KEPT + 1 {
            tables.add(table(&[&format!("button {n}")]), picture(200), 1);
        }
        assert!(tables.find(&named("e1", 1)).is_none());
        assert!(tables.find(&named("e2", 1)).is_some());
    }
}
