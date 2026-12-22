//! The one renderer: a page with AppKit's own controls.

mod control;
mod dart;
mod hold;
mod icon;
mod list;
mod look;
mod make;
mod parts;
mod reading;
mod row;
mod target;

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSLayoutAttribute, NSScrollView, NSStackView, NSUserInterfaceLayoutOrientation, NSView};
use objc2_foundation::NSEdgeInsets;

use crate::page::{Gap, Page, Row};
pub use icon::{Sign, icon};
pub use list::List;
use row::RowView;
pub use target::{Act, Target};

define_class!(
    /// It begins at the top, so a long page is scrolled to its beginning.
    // SAFETY: nothing of what NSStackView does is changed.
    #[unsafe(super(NSStackView))]
    #[thread_kind = MainThreadOnly]
    struct Column;

    impl Column {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

/// A page on the screen.
pub struct Sheet {
    scroll: Retained<NSScrollView>,
    column: Retained<Column>,
    width: f64,
    rows: RefCell<Vec<RowView>>,
    act: Act,
    mtm: MainThreadMarker,
}

impl Sheet {
    pub fn new(width: f64, act: Act, mtm: MainThreadMarker) -> Sheet {
        // SAFETY: `init` of an NSStackView.
        let column: Retained<Column> = unsafe { msg_send![Column::alloc(mtm), init] };
        column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        column.setAlignment(NSLayoutAttribute::Leading);
        column.setSpacing(look::GAP);
        column.setEdgeInsets(NSEdgeInsets {
            top: look::MARGIN,
            left: look::MARGIN,
            bottom: look::MARGIN,
            right: look::MARGIN,
        });
        column.setTranslatesAutoresizingMaskIntoConstraints(false);
        column.widthAnchor().constraintEqualToConstant(width).setActive(true);
        let scroll = NSScrollView::new(mtm);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDocumentView(Some(&column));
        let clip = scroll.contentView();
        column
            .topAnchor()
            .constraintEqualToAnchor(&clip.topAnchor())
            .setActive(true);
        column
            .leadingAnchor()
            .constraintEqualToAnchor(&clip.leadingAnchor())
            .setActive(true);
        Sheet {
            scroll,
            column,
            width,
            rows: RefCell::default(),
            act,
            mtm,
        }
    }

    /// Only what is different changes. `is_news`: the app says so, and what a
    /// control shows after the user touched it counts no more.
    pub fn show(&self, page: Page, is_news: bool) {
        let mut old = self.rows.take();
        let rows: Vec<RowView> = page
            .0
            .into_iter()
            .map(|row| match old.iter().position(|view| view.is_like(&row)) {
                Some(place) => {
                    let mut view = old.remove(place);
                    view.update(row, is_news);
                    view
                }
                None => self.make(row),
            })
            .collect();
        for gone in old {
            gone.view().removeFromSuperview();
        }
        for (place, row) in rows.iter().enumerate() {
            self.put(row, place);
        }
        for (row, next) in rows.iter().zip(rows.iter().skip(1)) {
            let gap = match next.gap() {
                Gap::None => 0.0,
                Gap::Usual => look::GAP,
                Gap::Wide => look::GAP_WIDE,
            };
            self.column.setCustomSpacing_afterView(gap, row.view());
        }
        *self.rows.borrow_mut() = rows;
    }

    fn make(&self, row: Row) -> RowView {
        let room = self.width - 2.0 * look::MARGIN;
        let made = RowView::new(row, room, &self.act, self.mtm);
        let width = made.view().widthAnchor();
        width.constraintEqualToConstant(room).setActive(true);
        made
    }

    /// One that is there already is not touched.
    fn put(&self, row: &RowView, place: usize) {
        let there = self.column.arrangedSubviews();
        if there.len() <= place || &*there.objectAtIndex(place) != row.view() {
            self.column.insertArrangedSubview_atIndex(row.view(), place as isize);
        }
    }

    pub fn view(&self) -> &NSView {
        &self.scroll
    }

    /// Of all of the page.
    pub fn height(&self) -> f64 {
        self.column.fittingSize().height
    }

    /// One can write in its first field at once.
    pub fn focus(&self) {
        let field = self.rows.borrow().iter().find_map(RowView::field);
        if let (Some(window), Some(field)) = (self.scroll.window(), field) {
            window.makeFirstResponder(Some(&field));
        }
    }

    /// It is as high as its page, whatever is next to it.
    pub fn hug(&self) {
        let (outside, inside) = (self.scroll.heightAnchor(), self.column.heightAnchor());
        outside.constraintEqualToAnchor(&inside).setActive(true);
    }
}
