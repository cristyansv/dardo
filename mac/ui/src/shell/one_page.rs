//! A window with one page, and as high as that.

use objc2::MainThreadMarker;
use objc2_foundation::NSSize;

use super::{Frame, Moved};
use crate::draw::{Act, Sheet};
use crate::page::Page;
use crate::place::Display;

pub struct OnePage {
    pub frame: Frame,
    sheet: Sheet,
}

impl OnePage {
    pub fn new(title: &str, width: f64, act: &Act, moved: Moved, mtm: MainThreadMarker) -> OnePage {
        let sheet = Sheet::new(width, act.clone(), mtm);
        // As high as anything until there is a page in it.
        let frame = Frame::new(title, NSSize::new(width, width), moved, mtm);
        frame.window.setContentView(Some(sheet.view()));
        OnePage { frame, sheet }
    }

    pub fn show(&self, page: Page, is_news: bool) {
        self.sheet.show(page, is_news);
        self.fit();
    }

    /// Its upper edge stays there if it can.
    fn fit(&self) {
        let window = &self.frame.window;
        let more = self.sheet.height() - window.contentLayoutRect().size.height;
        if more == 0.0 {
            return;
        }
        let mut frame = window.frame();
        frame.size.height += more;
        frame.origin.y -= more;
        let frame = window
            .screen()
            .map_or(frame, |screen| Display::of(&screen).inside(frame));
        window.setFrame_display(frame, true);
    }
}
