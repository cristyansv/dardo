//! The window of the history: the tasks on a plate at its left, and next to
//! them the one that the user looks at.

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
const TASK: Floor = Floor {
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
    task: Sheet,
}

impl History {
    pub fn new(act: &Act, moved: Moved, mtm: MainThreadMarker) -> History {
        let search = Sheet::new(SEARCH, act, mtm);
        search.hug();
        let list = List::new("Tasks", act, mtm);
        let task = Sheet::new(TASK, act, mtm);
        let all = beside(&above(search.view(), list.view(), mtm), task.view(), mtm);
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
            task,
        }
    }

    pub fn show(&self, search: Page, (tasks, chosen): (Page, Option<usize>), task: Page, is_news: bool) {
        self.search.show(search, is_news);
        self.list.show(tasks, chosen);
        self.task.show(task, is_news);
    }
}

/// The list has all that the search leaves.
fn above(search: &NSView, list: &NSView, mtm: MainThreadMarker) -> Retained<NSStackView> {
    let column = NSStackView::stackViewWithViews(&NSArray::from_slice(&[search, list]), mtm);
    column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    column.setAlignment(NSLayoutAttribute::Leading);
    column.setSpacing(0.0);
    for view in [search, list] {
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
    all.setFrameSize(NSSize::new(LEFT + TASK.width, HEIGHT));
    let plate = side(EDGE, mtm);
    plate.setFrame(area(0.0, 0.0, LEFT, HEIGHT));
    // It is flipped: what is above comes first.
    left.setFrame(area(EDGE, TOP, SEARCH.width, HEIGHT - TOP - 2.0 * EDGE));
    left.setTranslatesAutoresizingMaskIntoConstraints(true);
    right.setFrame(area(LEFT, 0.0, TASK.width, HEIGHT));
    plate.addSubview(left);
    all.addSubview(&plate);
    all.addSubview(right);
    for view in [left, &plate, right] {
        view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);
    }
    all
}
