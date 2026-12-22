//! A page that can be very long, of which the user picks a row: only the rows
//! one sees are made.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSControlTextEditingDelegate, NSScrollView, NSTableColumn, NSTableRowView, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSTableViewStyle, NSView,
};
use objc2_foundation::{NSIndexSet, NSInteger, NSNotification, NSObjectProtocol, NSString, ns_string};

use super::row::RowView;
use super::target::Act;
use crate::page::{Page, Row};

const HEIGHT: f64 = 28.0;

define_class!(
    /// What is chosen lies on grey, on which its words can be read as they
    /// are.
    // SAFETY: nothing else of what NSTableRowView does is changed.
    #[unsafe(super(NSTableRowView))]
    #[thread_kind = MainThreadOnly]
    struct Ground;

    impl Ground {
        #[unsafe(method(isEmphasized))]
        fn is_emphasized(&self) -> bool {
            false
        }
    }
);

struct Ivars {
    rows: RefCell<Vec<Row>>,
    /// What the page says is chosen.
    chosen: Cell<Option<usize>>,
    act: Act,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Rows;

    unsafe impl NSObjectProtocol for Rows {}

    unsafe impl NSTableViewDataSource for Rows {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn count(&self, _: &NSTableView) -> NSInteger {
            self.ivars().rows.borrow().len() as NSInteger
        }
    }

    unsafe impl NSControlTextEditingDelegate for Rows {}

    unsafe impl NSTableViewDelegate for Rows {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view(&self, table: &NSTableView, _: Option<&NSTableColumn>, place: NSInteger) -> Option<Retained<NSView>> {
            self.make(table, place)
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn ground(&self, _: &NSTableView, _: NSInteger) -> Option<Retained<NSTableRowView>> {
            // SAFETY: `init` of an NSTableRowView.
            let ground: Retained<Ground> = unsafe { msg_send![Ground::alloc(self.mtm()), init] };
            Some(ground.into_super())
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn can_be_chosen(&self, _: &NSTableView, place: NSInteger) -> bool {
            self.row(place).is_some_and(|row| row.press.is_some())
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn chose(&self, news: &NSNotification) {
            let table = news.object().and_then(|table| table.downcast::<NSTableView>().ok());
            let place = table.map_or(-1, |table| table.selectedRow());
            let is_known = usize::try_from(place).ok() == self.ivars().chosen.get();
            if let (false, Some(press)) = (is_known, self.row(place).and_then(|row| row.press)) {
                (self.ivars().act)(Box::new(move |own| press.run((), own)));
            }
        }
    }
);

impl Rows {
    fn make(&self, table: &NSTableView, place: NSInteger) -> Option<Retained<NSView>> {
        // The table hears of a click, and not the words.
        let row = Row {
            press: None,
            ..self.row(place)?
        };
        let view = RowView::new(row, table.bounds().size.width, &self.ivars().act, self.mtm());
        Some(view.view().into())
    }

    fn row(&self, place: NSInteger) -> Option<Row> {
        let place = usize::try_from(place).ok()?;
        self.ivars().rows.borrow().get(place).cloned()
    }
}

pub struct List {
    scroll: Retained<NSScrollView>,
    table: Retained<NSTableView>,
    rows: Retained<Rows>,
}

impl List {
    /// `name`: what VoiceOver calls it.
    pub fn new(name: &str, act: Act, mtm: MainThreadMarker) -> List {
        let rows = Rows::alloc(mtm).set_ivars(Ivars {
            rows: RefCell::default(),
            chosen: Cell::new(None),
            act,
        });
        // SAFETY: `init` of an NSObject.
        let rows: Retained<Rows> = unsafe { msg_send![super(rows), init] };
        let table = NSTableView::new(mtm);
        table.addTableColumn(&NSTableColumn::initWithIdentifier(
            NSTableColumn::alloc(mtm),
            ns_string!("rows"),
        ));
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Inset);
        table.setBackgroundColor(&NSColor::clearColor());
        table.setRowHeight(HEIGHT);
        table.setAccessibilityLabel(Some(&NSString::from_str(name)));
        // SAFETY: the list holds them for as long as the table is there.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(&*rows)));
            table.setDelegate(Some(ProtocolObject::from_ref(&*rows)));
        }
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&table));
        List { scroll, table, rows }
    }

    pub fn show(&self, page: Page, chosen: Option<usize>) {
        let known = self.rows.ivars();
        known.chosen.set(chosen);
        if *known.rows.borrow() != page.0 {
            *known.rows.borrow_mut() = page.0;
            self.table.reloadData();
        }
        match chosen {
            Some(place) => {
                let place = NSIndexSet::indexSetWithIndex(place);
                self.table.selectRowIndexes_byExtendingSelection(&place, false);
            }
            // SAFETY: nobody else is told.
            None => unsafe { self.table.deselectAll(None) },
        }
    }

    pub fn view(&self) -> &NSScrollView {
        &self.scroll
    }
}
