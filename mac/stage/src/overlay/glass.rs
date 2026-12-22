//! What blurs the screen under the painted glass: only views of AppKit can.

use freefall_system::Rect;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyClass;
use objc2_app_kit::{
    NSGlassEffectView, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindowOrderingMode,
};

use crate::paint::{Pane, rect};

/// A view that blurs all that is behind its window.
pub(super) struct Blur {
    pub view: Retained<NSView>,
    glass: Glass,
}

enum Glass {
    /// Of the system, which has it from macOS 26 on.
    Real(Retained<NSGlassEffectView>),
    Plain,
}

/// Those under what is painted on a view.
pub(super) struct Panes {
    marker: MainThreadMarker,
    on: Retained<NSView>,
    under: Retained<NSView>,
    laid: Vec<(Blur, Option<Pane>)>,
}

impl Blur {
    pub fn new(marker: MainThreadMarker) -> Blur {
        if AnyClass::get(c"NSGlassEffectView").is_some() {
            let view = NSGlassEffectView::new(marker);
            return Blur {
                view: view.clone().into_super(),
                glass: Glass::Real(view),
            };
        }
        let view = NSVisualEffectView::new(marker);
        view.setMaterial(NSVisualEffectMaterial::HUDWindow);
        view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        // Its window seldom has the keyboard.
        view.setState(NSVisualEffectState::Active);
        view.setWantsLayer(true);
        Blur {
            view: view.into_super(),
            glass: Glass::Plain,
        }
    }

    pub fn fit(&self, area: Rect, round: f64) {
        self.view.setFrame(rect(area));
        match &self.glass {
            Glass::Real(view) => view.setCornerRadius(round),
            Glass::Plain => {
                if let Some(layer) = self.view.layer() {
                    layer.setCornerRadius(round);
                    layer.setMasksToBounds(true);
                }
            }
        }
    }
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
