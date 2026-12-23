//! A page that can be very long, of which the user picks a row: only the rows
//! one sees are made.

use std::cell::{Cell, RefCell};

use freefall_stage::Scroll;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSControlTextEditingDelegate, NSTableColumn, NSTableRowView, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSTableViewStyle, NSView,
};
use objc2_foundation::{NSIndexSet, NSInteger, NSNotification, NSObjectProtocol, NSRect, NSSize, NSString, ns_string};

use super::faces;
use super::look::{INK, LENS, SHADOW, Theme};
use super::row::{Room, RowView};
use super::shapes::{area, capsule, fill, glowing, rim};
use super::target::Act;
use crate::page::{Page, Row};

const HEIGHT: f64 = 32.0;
/// From the edge to what lies under the chosen one, and from there to its
/// words.
const EDGE: f64 = 10.0;
const PAD: f64 = 10.0;

define_class!(
    /// What is chosen lies in a lens, as one of a few side by side does.
    // SAFETY: only how it is drawn is another.
    #[unsafe(super(NSTableRowView))]
    #[thread_kind = MainThreadOnly]
    struct Ground;

    impl Ground {
        /// Its words can be read as they are.
        #[unsafe(method(isEmphasized))]
        fn is_emphasized(&self) -> bool {
            false
        }

        #[unsafe(method(drawSelectionInRect:))]
        fn draw_lens(&self, _: NSRect) {
            let NSSize { width, height } = self.bounds().size;
            let lens = area(EDGE, 1.0, width - 2.0 * EDGE, height - 2.0);
            glowing(SHADOW, 3.0, 1.0, || fill(&capsule(lens), LENS));
            if Theme::of(self).is_strong {
                rim(lens, capsule, &[INK, INK], 0.0, 1.0);
            }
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
        let room = Room {
            width: table.bounds().size.width,
            pad: EDGE + PAD,
            least: faces::HEIGHT,
        };
        let view = RowView::new(row, room, &self.ivars().act, self.mtm());
        Some(view.view().into())
    }

    fn row(&self, place: NSInteger) -> Option<Row> {
        let place = usize::try_from(place).ok()?;
        self.ivars().rows.borrow().get(place).cloned()
    }
}

pub struct List {
    scroll: Retained<Scroll>,
    table: Retained<NSTableView>,
    rows: Retained<Rows>,
}

impl List {
    /// `name`: what VoiceOver calls it.
    pub fn new(name: &str, act: &Act, mtm: MainThreadMarker) -> List {
        let rows = Rows::alloc(mtm).set_ivars(Ivars {
            rows: RefCell::default(),
            chosen: Cell::new(None),
            act: act.clone(),
        });
        // SAFETY: `init` of an NSObject.
        let rows: Retained<Rows> = unsafe { msg_send![super(rows), init] };
        let table = NSTableView::new(mtm);
        table.addTableColumn(&NSTableColumn::initWithIdentifier(
            NSTableColumn::alloc(mtm),
            ns_string!("rows"),
        ));
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Plain);
        table.setBackgroundColor(&NSColor::clearColor());
        table.setRowHeight(HEIGHT);
        table.setIntercellSpacing(NSSize::ZERO);
        table.setAccessibilityLabel(Some(&NSString::from_str(name)));
        // SAFETY: the list holds them for as long as the table is there.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(&*rows)));
            table.setDelegate(Some(ProtocolObject::from_ref(&*rows)));
        }
        let scroll = Scroll::new(&table, mtm);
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

    /// The chosen one is where the user sees it.
    pub fn reveal(&self) {
        if let Some(place) = self.rows.ivars().chosen.get() {
            self.table.scrollRowToVisible(place as NSInteger);
        }
    }

    pub fn view(&self) -> &NSView {
        &self.scroll
    }
}
