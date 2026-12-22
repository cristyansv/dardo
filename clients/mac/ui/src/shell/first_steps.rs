//! The window of the first steps: a page, and under it the way on, which
//! stays where it is.

use objc2::MainThreadMarker;
use objc2_app_kit::NSWindowTitleVisibility;
use objc2_foundation::NSSize;

use super::{Frame, Moved, keep_width, together};
use crate::draw::{Act, Sheet};
use crate::page::Page;

const SIZE: NSSize = NSSize::new(560.0, 440.0);

pub struct FirstSteps {
    pub frame: Frame,
    page: Sheet,
    foot: Sheet,
}

impl FirstSteps {
    pub fn new(act: &Act, moved: Moved, mtm: MainThreadMarker) -> FirstSteps {
        let sheet = || Sheet::new(SIZE.width, act.clone(), mtm);
        let (page, foot) = (sheet(), sheet());
        foot.hug();
        let all = together(&[page.view(), foot.view()], true, mtm);
        keep_width(page.view(), SIZE.width);
        keep_width(foot.view(), SIZE.width);
        let frame = Frame::new("Freefall", SIZE, moved, mtm);
        // The page says what it is about.
        frame.window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        frame.window.setTitlebarAppearsTransparent(true);
        frame.window.setContentView(Some(&all));
        FirstSteps { frame, page, foot }
    }

    pub fn show(&self, page: Page, foot: Page, is_news: bool) {
        self.page.show(page, is_news);
        self.foot.show(foot, is_news);
    }
}
