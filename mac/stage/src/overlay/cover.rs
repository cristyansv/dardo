//! A window over a whole display. Clicks fall through all of it.

use freefall_system::{Display, Rect};
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSView, NSViewLayerContentsRedrawPolicy};
use objc2_quartz_core::CALayer;

use super::panel::{Level, Setting, Window};
use super::voice_over::{tell_of, words};
use crate::paint::rect;

pub(super) struct Cover {
    pub display: Display,
    pub window: Window,
    view: Retained<NSView>,
    /// The notes that VoiceOver knows, by their numbers, and where.
    notes: Vec<(u64, Rect)>,
}

impl Cover {
    pub fn new(setting: &Setting, level: Level, display: Display, painted: &CALayer) -> Cover {
        let room = rect(Rect::new(0.0, 0.0, display.area.w, display.area.h));
        let view = NSView::initWithFrame(NSView::alloc(setting.marker), room);
        view.setWantsLayer(true);
        // The view itself paints nothing: it needs no picture as large as the
        // display.
        view.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::Never);
        view.layer().expect("it has just got one").addSublayer(painted);
        Cover {
            display,
            window: Window::new(setting, level, &view, display.area, None),
            view,
            notes: Vec::new(),
        }
    }

    /// For VoiceOver.
    pub fn tell_of<'a>(&self, parts: impl IntoIterator<Item = &'a AnyObject>) {
        tell_of(&self.view, parts);
    }

    /// Each with its number, what it says and where it is.
    pub fn tell_notes<'a>(&mut self, notes: impl Iterator<Item = (u64, &'a str, Rect)> + Clone, setting: &Setting) {
        let places = notes.clone().map(|(number, _, area)| (number, area));
        if places.clone().eq(self.notes.iter().copied()) {
            return;
        }
        self.notes = places.collect();
        let part = |(_, says, area)| words(setting.marker, &format!("Freefall note: {says}"), area, setting.main());
        let parts: Vec<_> = notes.map(part).collect();
        self.tell_of(parts.iter().map(|part| &**part));
    }
}
