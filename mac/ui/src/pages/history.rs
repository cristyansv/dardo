//! What they asked for lately, by day, and all there is to know of one.

use freefall_app::{View, Wish, words};
use freefall_protocol::brain::Order;

use super::order::{line_of, page_of};
use crate::own::Own;
use crate::page::{Page, Row, bare, button, field, label};

pub fn search(own: &Own) -> Page {
    let search = field(&own.search, "Search", |text, own| own.search = text, |_| {});
    Page::from([bare(search.named("Search")).loose()])
}

/// The place of the chosen one is there too.
pub fn orders(view: &View, own: &Own) -> (Page, Option<usize>) {
    let mut rows: Vec<Row> = vec![];
    let mut place = None;
    let mut last = None;
    let chosen = chosen(view, own).map(|order| order.at);
    for order in found(view, own) {
        let (at, day) = (order.at, own.clock.day_name(order.at));
        if last.as_ref() != Some(&day) {
            rows.push(label(&day));
            last = Some(day);
        }
        if chosen == Some(at) {
            place = Some(rows.len());
        }
        rows.push(line_of(order, own.clock.time(at)).opens(move |own| own.order = Some(at)));
    }
    if rows.is_empty() {
        let none = if own.search.trim().is_empty() {
            "Nothing yet"
        } else {
            "Nothing has these words"
        };
        rows.push(label(none));
    }
    (Page(rows), place)
}

fn found<'a>(view: &'a View, own: &Own) -> impl Iterator<Item = &'a Order> {
    let search = own.search.trim().to_lowercase();
    view.orders
        .iter()
        .filter(move |order| words::asked(order).to_lowercase().contains(&search))
}

/// Until they choose one it is the last one.
fn chosen<'a>(view: &'a View, own: &Own) -> Option<&'a Order> {
    let is_chosen = |order: &&Order| Some(order.at) == own.order;
    found(view, own).find(is_chosen).or_else(|| found(view, own).next())
}

/// Under the list, while anything is kept. It asks once, in its own place.
pub fn forget(view: &View, own: &Own) -> Page {
    if !view.keeps_anything() {
        return Page::default();
    }
    if !own.forgets {
        return Page::from([label("Delete all").opens(|own| own.forgets = true)]);
    }
    let cancel = button("Cancel", |own| own.forgets = false);
    let delete = button("Delete", |own| {
        own.forgets = false;
        own.wish(Wish::Forget);
    });
    let asks = label("Delete the history, its memory and all recordings?").wrapped();
    let answers = Row {
        controls: vec![cancel, delete],
        ..label("")
    };
    Page::from([asks, answers])
}

pub fn order(view: &View, own: &Own) -> Page {
    let chosen = chosen(view, own);
    chosen.map(|order| page_of(order, &own.clock)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::Settings;
    use freefall_protocol::brain::End;

    use super::*;
    use crate::testing::samples::{self, NOW};

    const DAY: f64 = 86_400.0;

    fn view(orders: Vec<Order>) -> View {
        View {
            orders: Arc::new(orders),
            ..View::default()
        }
    }

    fn done(said: &str, at: f64) -> Order {
        samples::order(said, at, End::Done)
    }

    fn own() -> Own {
        let mut own = Own::default();
        own.clock.now = NOW;
        own
    }

    fn looking_for(search: &str, order: Option<f64>) -> Own {
        Own {
            search: search.into(),
            order,
            ..own()
        }
    }

    fn title(view: &View, own: &Own) -> String {
        order(view, own).words()[0].to_owned()
    }

    #[test]
    fn they_are_there_by_day() {
        let view = view(vec![
            done("Book the dentist", NOW - 5.0),
            done("Rename the photos", NOW - 60.0),
            done("Mute the notifications", NOW - DAY),
            done("Find a train", NOW - 8.0 * DAY),
            done("Read the mail", NOW - 9.0 * DAY),
        ]);
        let (page, _) = orders(&view, &own());
        assert_eq!(
            page.words(),
            [
                "Today",
                "Book the dentist",
                "15:03",
                "Rename the photos",
                "15:03",
                "Yesterday",
                "Mute the notifications",
                "15:04",
                "14 Dec",
                "Find a train",
                "15:04",
                "13 Dec",
                "Read the mail",
                "15:04",
            ]
        );
    }

    #[test]
    fn one_opens_when_it_is_chosen() {
        let mut own = own();
        let view = view(vec![
            done("Book the dentist", NOW - 60.0),
            done("Find a train", NOW - 120.0),
        ]);
        // The last one, until they choose another.
        assert_eq!(
            (title(&view, &own), orders(&view, &own).1),
            ("Book the dentist".into(), Some(1))
        );
        orders(&view, &own).0.open("Find a train", &mut own);
        assert_eq!(
            (title(&view, &own), orders(&view, &own).1),
            ("Find a train".into(), Some(2))
        );
    }

    #[test]
    fn a_search_leaves_those_that_have_the_words() {
        let view = view(vec![done("Shopping", NOW - 60.0), done("Draft\nnotes", NOW - 120.0)]);
        let chosen = Some(NOW - 60.0);
        let found = |search: &str| orders(&view, &looking_for(search, chosen)).0.words().len();
        assert_eq!((found("  draft NOTES\n"), found("\t \n")), (3, 5));
        assert_eq!(title(&view, &looking_for("notes", chosen)), "Draft notes");
        assert_eq!(title(&view, &looking_for("", chosen)), "Shopping");
        for (view, search, says) in [
            (&view, "draft  notes", "Nothing has these words"),
            (&View::default(), "", "Nothing yet"),
        ] {
            assert_eq!(orders(view, &looking_for(search, chosen)).0.words(), [says]);
            assert!(order(view, &looking_for(search, chosen)).0.is_empty());
        }
        let mut own = own();
        super::search(&own).write("Search", "notes", &mut own);
        assert_eq!(own.search, "notes");
    }

    #[test]
    fn all_of_it_is_deleted_after_one_question() {
        let mut own = own();
        let nothing = View::default();
        assert!(forget(&nothing, &own).0.is_empty());
        let settings = Settings {
            record: true,
            ..Settings::default()
        };
        let recorded = View {
            settings: Arc::new(settings),
            ..nothing
        };
        assert_eq!(forget(&recorded, &own).words(), ["Delete all"], "what they asked for");
        let view = view(vec![done("Shopping", NOW - 60.0)]);
        forget(&view, &own).open("Delete all", &mut own);
        let asks = "Delete the history, its memory and all recordings?";
        assert_eq!(forget(&view, &own).words(), [asks], "that is more than the list");
        forget(&view, &own).press("Cancel", &mut own);
        assert_eq!(forget(&view, &own).words(), ["Delete all"]);
        assert!(own.todo.is_empty());
        own.forgets = true;
        forget(&view, &own).press("Delete", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Forget]));
        assert!(!own.forgets);
        own.forgets = true;
        own.turn_away();
        assert_eq!(forget(&view, &own).words(), ["Delete all"], "they closed it");
    }
}
