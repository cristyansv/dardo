//! A view that is only there to look at.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAccessibility, NSAccessibilityImageRole, NSView};
use objc2_foundation::{NSEdgeInsets, NSRect, NSSize};

/// Draws in an area, whose origin is at the top left.
pub type Draw = Box<dyn Fn(NSRect)>;

pub struct Ivars {
    size: NSSize,
    /// Its light needs so much more on every side, which nobody has to leave
    /// free.
    glow: f64,
    draw: RefCell<Draw>,
}

define_class!(
    // SAFETY: a view that draws itself.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Drawn;

    impl Drawn {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            (self.ivars().draw.borrow())(self.bounds());
        }

        #[unsafe(method(intrinsicContentSize))]
        fn size(&self) -> NSSize {
            self.ivars().size
        }

        #[unsafe(method(alignmentRectInsets))]
        fn insets(&self) -> NSEdgeInsets {
            around(self.ivars().glow)
        }
    }
);

impl Drawn {
    pub fn new(size: NSSize, glow: f64, mtm: MainThreadMarker) -> Retained<Drawn> {
        let view = Drawn::alloc(mtm).set_ivars(Ivars {
            size,
            glow,
            draw: RefCell::new(Box::new(|_| {})),
        });
        // SAFETY: `init` of an NSView.
        let view: Retained<Drawn> = unsafe { msg_send![super(view), init] };
        // SAFETY: a constant of AppKit.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
        view
    }

    pub fn show(&self, draw: Draw) {
        drop(self.ivars().draw.replace(draw));
        self.setNeedsDisplay(true);
    }
}

pub fn around(inset: f64) -> NSEdgeInsets {
    NSEdgeInsets {
        top: inset,
        left: inset,
        bottom: inset,
        right: inset,
    }
}
