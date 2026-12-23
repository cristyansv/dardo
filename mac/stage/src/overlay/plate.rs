//! The glass that a card is made of, with what lies on it.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSAutoresizingMaskOptions, NSView, NSWindowOrderingMode,
};
use objc2_foundation::{NSSize, NSString};

use crate::blur::Blur;
use crate::geometry::Size;
use crate::paint::{Around, Canvas, Glass};
use crate::sheet::Sheet;

pub(crate) struct Plate {
    pub view: Retained<NSView>,
    pub size: Size,
    round: f64,
    glass: Glass,
}

impl Plate {
    /// As large as `on`, once that is as large as the user wants what they read.
    /// `round`: how round its corners are before that.
    pub fn new(main: MainThreadMarker, canvas: Canvas, on: &Sheet, round: f64) -> Plate {
        let zoom = canvas.zoom();
        let size = on.grow(zoom);
        let size = Size::new(size.w.ceil(), size.h.ceil());
        let round = round * zoom;
        let glass = Glass::alone(canvas, canvas.look.glass());
        glass.fit(size, round);
        let under = Sheet::new(main, size);
        under.show(&glass.layer);
        let view = Sheet::new(main, size);
        view.addSubview(&under);
        view.addSubview(on);
        view.setAccessibilityElement(true);
        // SAFETY: a constant of AppKit.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        Plate {
            view: view.into_super(),
            size,
            round,
            glass,
        }
    }

    /// As large as that while it grows or shrinks, with `around` around it. What
    /// is on it stays where it is, and ends where the glass does.
    pub fn fit(&self, size: Size, around: &Around) {
        self.view.setFrameSize(NSSize::new(size.w, size.h));
        self.view.setClipsToBounds(true);
        self.glass.fit(size, self.round);
        around.fit(size, self.round);
    }

    /// Its shadow and its edge, from its top left corner. They lie outside of it.
    pub fn around(&self, canvas: Canvas) -> Around {
        let around = Around::new(canvas);
        around.fit(self.size, self.round);
        around
    }

    /// To who cannot see it.
    pub fn say(&self, words: &str) {
        self.view.setAccessibilityLabel(Some(&NSString::from_str(words)));
    }

    /// The screen behind it is blurred.
    pub fn blur(&self, main: MainThreadMarker) {
        let blur = Blur::new(main);
        blur.fit(self.size.at(0.0, 0.0), self.round);
        // It is always as large as the card.
        blur.view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        self.view
            .addSubview_positioned_relativeTo(&blur.view, NSWindowOrderingMode::Below, None);
    }
}
