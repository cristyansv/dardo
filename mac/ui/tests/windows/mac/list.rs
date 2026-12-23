//! A page that can be very long.

use std::cell::RefCell;
use std::rc::Rc;

use freefall_ui::testing::page::*;
use freefall_ui::testing::{Act, Content, List, OffScreen, Own, samples};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSTableView, NSTableViewDelegate, NSView};
use objc2_foundation::{NSIndexSet, NSSize};

use super::look;

struct Shown {
    list: List,
    table: Retained<NSTableView>,
    _window: OffScreen,
    own: Rc<RefCell<Own>>,
}

impl Shown {
    fn new(rows: usize, chosen: Option<usize>, mtm: MainThreadMarker) -> Shown {
        Shown::with(page(rows), chosen, 240.0, mtm)
    }

    fn with(page: Page, chosen: Option<usize>, width: f64, mtm: MainThreadMarker) -> Shown {
        let own = Rc::new(RefCell::new(Own::default()));
        let act = {
            let own = own.clone();
            Rc::new(move |what: Box<dyn FnOnce(&mut Own)>| what(&mut own.borrow_mut()))
        };
        let act: Act = act;
        let list = List::new("Tasks", &act, mtm);
        list.show(page, chosen);
        let window = OffScreen::new(list.view(), NSSize::new(width, 300.0), mtm);
        list.view().layoutSubtreeIfNeeded();
        let table = look::first(list.view());
        Shown {
            list,
            table,
            _window: window,
            own,
        }
    }

    fn select(&self, row: usize) {
        let rows = NSIndexSet::indexSetWithIndex(row);
        self.table.selectRowIndexes_byExtendingSelection(&rows, false);
    }
}

/// The first one is a heading.
fn page(rows: usize) -> Page {
    let entry = |n: usize| entry(format!("Task {n}")).opens(move |own| own.search += &format!("{n} "));
    Page([label("Today")].into_iter().chain((1..rows).map(entry)).collect())
}

pub fn a_long_list_makes_only_the_rows_one_sees(mtm: MainThreadMarker) {
    let shown = Shown::new(200, None, mtm);
    assert_eq!(shown.table.numberOfRows(), 200);
    let made = |row| shown.table.viewAtColumn_row_makeIfNecessary(0, row, false).is_some();
    assert!(made(0) && made(5) && !made(150));
}

pub fn a_row_that_is_chosen_tells_the_page_and_no_other_does(mtm: MainThreadMarker) {
    let shown = Shown::new(9, Some(3), mtm);
    assert_eq!(shown.table.selectedRow(), 3);
    assert_eq!(shown.own.borrow().search, "", "the page knows it already");
    shown.select(5);
    assert_eq!(shown.own.borrow().search, "5 ");
    // The page says so itself, and there is more in it.
    shown.list.show(page(12), Some(7));
    assert_eq!((shown.table.selectedRow(), shown.table.numberOfRows()), (7, 12));
    assert_eq!(shown.own.borrow().search, "5 ");
    // SAFETY: the list still holds it.
    let delegate = unsafe { shown.table.delegate() }.expect("whoever knows the rows");
    let can = |row| delegate.tableView_shouldSelectRow(&shown.table, row);
    assert!(can(1) && !can(0), "a heading is no task");
}

pub fn a_list_stays_where_one_scrolled_it(mtm: MainThreadMarker) {
    let shown = Shown::new(200, Some(1), mtm);
    shown.table.scrollRowToVisible(150);
    let before = shown.table.visibleRect();
    shown.list.show(page(200), Some(1));
    shown.list.show(page(201), Some(1));
    assert_eq!(shown.table.visibleRect(), before);
}

/// The box is a little wider than the list in the window.
pub fn a_line_of_the_history_fits_wherever_it_stands(mtm: MainThreadMarker) {
    let content = freefall_ui::testing::Shown::History.content(&samples::ready(), &samples::own());
    let Content::History { orders: (page, _), .. } = content else {
        panic!("it is the history")
    };
    let failed = page.0.iter().find(|row| row.mark.is_some()).expect("one that failed");
    for width in [268.0, 300.0] {
        let shown = Shown::with(page.clone(), None, width, mtm);
        let said = |words: &str| look::saying(shown.list.view(), words);
        assert!(said(&failed.words).toolTip().is_some(), "its words are cut");
        assert!(said(&failed.note).toolTip().is_none(), "and its time is whole");
        let times = page.0.iter().filter(|row| row.mark.is_none() && !row.note.is_empty());
        for time in times {
            let end = look::ends(&said(&time.note));
            // A 1 has more room around it than a 9.
            assert!((width - 20.0 - end).abs() <= 2.0, "{}: {end} of {width}", time.note);
        }
        let sign = look::named::<NSView>(shown.list.view(), "Not done");
        assert!(look::ends(&sign) <= width - 20.0, "inside of the row");
        assert!(look::ends(&said(&failed.note)) < look::ends(&sign));
    }
}
