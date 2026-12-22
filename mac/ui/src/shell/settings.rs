//! The window of the settings, as high as its page.

use objc2::MainThreadMarker;
use objc2_foundation::NSSize;

use super::{Frame, Moved};
use crate::draw::{Act, Sheet};
use crate::page::Page;
use crate::place::Display;

/// So high until there is a page in it.
const SIZE: NSSize = NSSize::new(460.0, 340.0);

pub struct Settings {
    pub frame: Frame,
    sheet: Sheet,
}

impl Settings {
    pub fn new(act: &Act, moved: Moved, mtm: MainThreadMarker) -> Settings {
        let sheet = Sheet::new(SIZE.width, act.clone(), mtm);
        let frame = Frame::new("Settings", SIZE, moved, mtm);
        frame.window.setContentView(Some(sheet.view()));
        Settings { frame, sheet }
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
