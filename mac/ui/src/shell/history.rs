//! The window of the history: a search over the tasks, and one of them.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSBox, NSBoxType, NSView, NSWindowStyleMask};
use objc2_foundation::NSSize;

use super::{Frame, Moved, keep_width, together};
use crate::draw::{Act, List, Sheet};
use crate::page::Page;

const LEFT: f64 = 260.0;
const RIGHT: f64 = 560.0;
const SIZE: NSSize = NSSize::new(LEFT + 1.0 + RIGHT, 520.0);

pub struct History {
    pub frame: Frame,
    search: Sheet,
    list: List,
    task: Sheet,
}

impl History {
    pub fn new(act: &Act, moved: Moved, mtm: MainThreadMarker) -> History {
        let search = Sheet::new(LEFT, act.clone(), mtm);
        search.hug();
        let list = List::new("Tasks", act.clone(), mtm);
        let task = Sheet::new(RIGHT, act.clone(), mtm);
        let left = together(&[search.view(), list.view()], true, mtm);
        let edge = NSBox::new(mtm);
        edge.setBoxType(NSBoxType::Separator);
        let all = together(&[&left, &edge, task.view()], false, mtm);
        for (view, width) in [
            (search.view(), LEFT),
            (list.view(), LEFT),
            (&edge, 1.0),
            (task.view(), RIGHT),
        ] {
            keep_width(view, width);
        }
        for view in [&*left as &NSView, &edge, task.view()] {
            view.heightAnchor()
                .constraintEqualToAnchor(&all.heightAnchor())
                .setActive(true);
        }
        let frame = Frame::new("History", SIZE, moved, mtm);
        let window = &frame.window;
        window.setStyleMask(window.styleMask() | NSWindowStyleMask::Resizable);
        // Only higher: every row has its width.
        window.setContentMinSize(NSSize::new(SIZE.width, SIZE.height / 2.0));
        window.setContentMaxSize(NSSize::new(SIZE.width, f64::MAX));
        window.setContentView(Some(&all));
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
