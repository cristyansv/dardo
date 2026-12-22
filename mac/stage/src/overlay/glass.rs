//! What blurs the screen under each piece of painted glass.

use freefall_system::Rect;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSWindowOrderingMode};

use crate::blur::Blur;
use crate::paint::Pane;

/// Those under what is painted on a view.
pub(super) struct Panes {
    marker: MainThreadMarker,
    on: Retained<NSView>,
    under: Retained<NSView>,
    laid: Vec<(Blur, Option<Pane>)>,
}

impl Panes {
    pub fn new(marker: MainThreadMarker, on: &Retained<NSView>, under: &Retained<NSView>) -> Panes {
        Panes {
            marker,
            on: on.clone(),
            under: under.clone(),
            laid: Vec::new(),
        }
    }

    /// The ones there are now, on a display.
    pub fn lay(&mut self, panes: impl IntoIterator<Item = Pane>, display: Rect) {
        let mut panes = panes.into_iter().filter(|pane| pane.opacity > 0.0).fuse();
        for (blur, was) in &mut self.laid {
            be(blur, was, panes.next(), display);
        }
        for pane in panes {
            let blur = Blur::new(self.marker);
            self.on
                .addSubview_positioned_relativeTo(&blur.view, NSWindowOrderingMode::Below, Some(&self.under));
            let mut was = None;
            be(&blur, &mut was, Some(pane), display);
            self.laid.push((blur, was));
        }
    }
}

fn be(blur: &Blur, was: &mut Option<Pane>, pane: Option<Pane>, display: Rect) {
    if *was == pane {
        return;
    }
    *was = pane;
    blur.view.setHidden(pane.is_none());
    if let Some(Pane { area, round, opacity }) = pane {
        // AppKit counts from the bottom.
        let bottom = display.bottom() - area.bottom();
        blur.fit(Rect::new(area.x - display.x, bottom, area.w, area.h), round);
        blur.view.setAlphaValue(opacity);
    }
}
