//! The window of the history: what the user asked for on a plate at its left,
//! and next to it the one that they look at.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSLayoutAttribute, NSStackView, NSUserInterfaceLayoutOrientation, NSView,
    NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize};

use super::{Frame, Moved};
use crate::draw::{Act, Floor, Lie, List, Sheet, side};
use crate::page::Page;

const HEIGHT: f64 = 560.0;
const LEAST: f64 = 360.0;
/// Of the left part.
const LEFT: f64 = 284.0;
/// Around the plate that it has.
const EDGE: f64 = 8.0;
/// Over what is on that, for the button that closes the window.
const TOP: f64 = 44.0;
const SEARCH: Floor = Floor {
    width: LEFT - 2.0 * EDGE,
    top: 0.0,
    bottom: 10.0,
    edge: 10.0,
    pad: 0.0,
    lie: Lie::Plates,
};
/// It is under the list, with its words under those of that one.
const FORGET: Floor = Floor {
    bottom: 0.0,
    edge: 20.0,
    lie: Lie::Menu,
    ..SEARCH
};
const ORDER: Floor = Floor {
    width: 548.0,
    top: 26.0,
    bottom: 28.0,
    edge: 20.0,
    pad: 16.0,
    lie: Lie::Plates,
};

pub struct History {
    pub frame: Frame,
    search: Sheet,
    list: List,
    forget: Sheet,
    order: Sheet,
}

impl History {
    pub fn new(act: &Act, moved: Moved, mtm: MainThreadMarker) -> History {
        let [search, forget, order] = [SEARCH, FORGET, ORDER].map(|floor| Sheet::new(floor, act, mtm));
        search.hug();
        forget.hug();
        let list = List::new("What you asked for", act, mtm);
        let left = column(&[search.view(), list.view(), forget.view()], mtm);
        let all = beside(&left, order.view(), mtm);
        let frame = Frame::new("History", &all, moved, mtm);
        let window = &frame.window;
        window.setStyleMask(window.styleMask() | NSWindowStyleMask::Resizable);
        // Only higher: every row has its width.
        let width = all.frame().size.width;
        window.setContentMinSize(NSSize::new(width, LEAST));
        window.setContentMaxSize(NSSize::new(width, f64::MAX));
        History {
            frame,
            search,
            list,
            forget,
            order,
        }
    }

    pub fn show(&self, [search, forget, order]: [Page; 3], (orders, chosen): (Page, Option<usize>), is_news: bool) {
        self.search.show(search, is_news);
        self.list.show(orders, chosen);
        self.forget.show(forget, is_news);
        self.order.show(order, is_news);
    }

    /// The one that they look at may be far down in the list.
    pub fn reveal(&self) {
        self.frame.window.layoutIfNeeded();
        self.list.reveal();
    }
}

/// The list has all that the others leave.
fn column(views: &[&NSView], mtm: MainThreadMarker) -> Retained<NSStackView> {
    let column = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    column.setAlignment(NSLayoutAttribute::Leading);
    column.setSpacing(0.0);
    for view in views {
        let width = view.widthAnchor().constraintEqualToConstant(SEARCH.width);
        width.setActive(true);
    }
    column
}

/// The left part on its plate, and the right one. Both are as high as the
/// window.
fn beside(left: &NSView, right: &NSView, mtm: MainThreadMarker) -> Retained<NSView> {
    let area = |x: f64, y: f64, width: f64, height: f64| NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
    let all = NSView::new(mtm);
    all.setFrameSize(NSSize::new(LEFT + ORDER.width, HEIGHT));
    let plate = side(EDGE, mtm);
    plate.setFrame(area(0.0, 0.0, LEFT, HEIGHT));
    // It is flipped: what is above comes first.
    left.setFrame(area(EDGE, TOP, SEARCH.width, HEIGHT - TOP - 2.0 * EDGE));
    left.setTranslatesAutoresizingMaskIntoConstraints(true);
    right.setFrame(area(LEFT, 0.0, ORDER.width, HEIGHT));
    plate.addSubview(left);
    all.addSubview(&plate);
    all.addSubview(right);
    for view in [left, &plate, right] {
        view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);
    }
    all
}
