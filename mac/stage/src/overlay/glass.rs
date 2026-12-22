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

/// Under what is painted on a view.
pub(super) struct Panes {
    marker: MainThreadMarker,
    on: Retained<NSView>,
    under: Retained<NSView>,
    laid: Vec<Laid>,
}

struct Laid {
    view: Retained<NSView>,
    glass: Glass,
    pane: Option<Pane>,
}

enum Glass {
    /// Of the system, which has it from macOS 26 on.
    Real(Retained<NSGlassEffectView>),
    Blur,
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
        let mut panes = panes.into_iter().filter(|pane| pane.opacity > 0.0);
        for laid in &mut self.laid {
            laid.be(panes.next(), display);
        }
        for pane in panes {
            let mut laid = Laid::new(self.marker);
            self.on
                .addSubview_positioned_relativeTo(&laid.view, NSWindowOrderingMode::Below, Some(&self.under));
            laid.be(Some(pane), display);
            self.laid.push(laid);
        }
    }
}

impl Laid {
    fn new(marker: MainThreadMarker) -> Laid {
        if AnyClass::get(c"NSGlassEffectView").is_some() {
            let view = NSGlassEffectView::new(marker);
            return Laid {
                view: view.clone().into_super(),
                glass: Glass::Real(view),
                pane: None,
            };
        }
        let view = NSVisualEffectView::new(marker);
        view.setMaterial(NSVisualEffectMaterial::HUDWindow);
        view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        // Its window never has the keyboard.
        view.setState(NSVisualEffectState::Active);
        view.setWantsLayer(true);
        Laid {
            view: view.into_super(),
            glass: Glass::Blur,
            pane: None,
        }
    }

    fn be(&mut self, pane: Option<Pane>, display: Rect) {
        if self.pane == pane {
            return;
        }
        self.pane = pane;
        self.view.setHidden(pane.is_none());
        let Some(Pane { area, round, opacity }) = pane else {
            return;
        };
        // AppKit counts from the bottom.
        let bottom = display.bottom() - area.bottom();
        self.view
            .setFrame(rect(Rect::new(area.x - display.x, bottom, area.w, area.h)));
        self.view.setAlphaValue(opacity);
        match &self.glass {
            Glass::Real(view) => view.setCornerRadius(round),
            Glass::Blur => {
                if let Some(layer) = self.view.layer() {
                    layer.setCornerRadius(round);
                    layer.setMasksToBounds(true);
                }
            }
        }
    }
}
