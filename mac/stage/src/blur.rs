//! What blurs the screen behind a window: only views of AppKit can.

use freefall_system::Rect;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyClass;
use objc2_app_kit::{
    NSGlassEffectView, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView,
};

use crate::paint::rect;

/// A view that blurs all that is behind its window.
pub struct Blur {
    pub view: Retained<NSView>,
    glass: Glass,
}

enum Glass {
    /// Of the system, which has it from macOS 26 on.
    Real(Retained<NSGlassEffectView>),
    Plain,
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
        self.round(round);
    }

    pub fn round(&self, round: f64) {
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
