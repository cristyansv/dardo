//! A window with one page, and as high as that.

use objc2::MainThreadMarker;
use objc2_foundation::NSSize;

use super::{Frame, Moved};
use crate::draw::{Act, Floor, Lie, Sheet};
use crate::page::Page;
use crate::place::Display;

/// As wide as somebody says.
const FLOOR: Floor = Floor {
    width: 0.0,
    top: 46.0,
    bottom: 18.0,
    edge: 20.0,
    pad: 16.0,
    lie: Lie::Plates,
};

pub struct OnePage {
    pub frame: Frame,
    sheet: Sheet,
}

impl OnePage {
    pub fn new(title: &str, width: f64, act: &Act, moved: Moved, mtm: MainThreadMarker) -> OnePage {
        let sheet = Sheet::new(Floor { width, ..FLOOR }, act, mtm);
        // As high as anything until there is a page in it.
        sheet.view().setFrameSize(NSSize::new(width, width));
        let frame = Frame::new(title, sheet.view(), moved, mtm);
        OnePage { frame, sheet }
    }

    pub fn show(&self, page: Page, is_news: bool) {
        self.sheet.show(page, is_news);
        self.fit();
    }

    /// Its upper edge stays there if it can.
    fn fit(&self) {
        let window = &self.frame.window;
        let mut frame = window.frame();
        let more = self.sheet.height() - frame.size.height;
        if more == 0.0 {
            return;
        }
        frame.size.height += more;
        frame.origin.y -= more;
        let frame = window
            .screen()
            .map_or(frame, |screen| Display::of(&screen).inside(frame));
        window.setFrame_display(frame, true);
    }
}
