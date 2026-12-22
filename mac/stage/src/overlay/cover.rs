//! A window over a whole display. Clicks fall through all of it.

use freefall_system::{Display, Rect};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSView, NSViewLayerContentsRedrawPolicy};
use objc2_quartz_core::CALayer;

use super::glass::Panes;
use super::panel::{Level, Setting, Window};
use super::voice_over::{tell_of, words};
use crate::brand::NAME;
use crate::paint::{Pane, rect};

pub(super) struct Cover {
    pub display: Display,
    pub window: Window,
    view: Retained<NSView>,
    /// None where the user wants no glass.
    panes: Option<Panes>,
    /// The notes that VoiceOver knows, by their numbers, and where.
    notes: Vec<(u64, Rect)>,
}

impl Cover {
    pub fn new(setting: &Setting, level: Level, display: Display, painted: &CALayer) -> Cover {
        let view = empty(setting.marker, display.area);
        let on = empty(setting.marker, display.area);
        on.layer().expect("it has got one").addSublayer(painted);
        view.addSubview(&on);
        Cover {
            display,
            window: Window::new(setting, level, &view, display.area, None),
            panes: setting.look.is_glass().then(|| Panes::new(setting.marker, &view, &on)),
            view,
            notes: Vec::new(),
        }
    }

    /// The screen is blurred there, under what is painted.
    pub fn lay(&mut self, panes: impl IntoIterator<Item = Pane>) {
        if let Some(under) = &mut self.panes {
            under.lay(panes, self.display.area);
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
        let part = |(_, says, area)| words(setting.marker, &format!("{NAME} note: {says}"), area, setting.main());
        let parts: Vec<_> = notes.map(part).collect();
        self.tell_of(parts.iter().map(|part| &**part));
    }
}

/// As large as the display. It paints nothing itself, and needs no picture of
/// that size.
fn empty(marker: MainThreadMarker, display: Rect) -> Retained<NSView> {
    let room = rect(Rect::new(0.0, 0.0, display.w, display.h));
    let view = NSView::initWithFrame(NSView::alloc(marker), room);
    view.setWantsLayer(true);
    view.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::Never);
    view
}
