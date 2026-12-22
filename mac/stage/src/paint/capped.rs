//! A text whose code lies on small caps of glass.

use std::ptr::NonNull;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_app_kit::{NSBackgroundColorAttributeName, NSColor, NSLayoutManager, NSTrackingAttributeName};
use objc2_foundation::{NSMutableAttributedString, NSNumber, NSRange, NSRect};

use super::cap::{self, SIDE};
use super::place::rect;
use super::words::colour;
use crate::theme::Look;

/// What they are asked for with. It is only a sign: a cap has its own colours.
fn sign(look: Look) -> Retained<NSColor> {
    colour(look.sunken())
}

/// The letters there get a cap, and room for it at their sides.
pub(crate) fn put_on_a_cap(text: &NSMutableAttributedString, letters: NSRange, look: Look) {
    // SAFETY: the values are of the kinds that these attributes take, and all
    // places are inside of the text.
    unsafe {
        text.addAttribute_value_range(NSBackgroundColorAttributeName, &sign(look), letters);
        let before = letters.location.checked_sub(1);
        for last in before.into_iter().chain([letters.end() - 1]) {
            text.addAttribute_value_range(NSTrackingAttributeName, &NSNumber::new_f64(SIDE), NSRange::new(last, 1));
        }
    }
}

define_class!(
    // SAFETY: a layout manager may have subclasses, and this one is not
    // dropped in a way of its own.
    #[unsafe(super(NSLayoutManager))]
    #[ivars = Look]
    /// It knows the caps of a text, and paints them.
    pub(crate) struct Capped;

    impl Capped {
        #[unsafe(method(fillBackgroundRectArray:count:forCharacterRange:color:))]
        fn fill(&self, areas: NonNull<NSRect>, count: usize, letters: NSRange, with: &NSColor) {
            let look = *self.ivars();
            if *with != *sign(look) {
                // What is selected is painted like this too.
                // SAFETY: with what it was called with.
                return unsafe {
                    msg_send![super(self), fillBackgroundRectArray: areas, count: count, forCharacterRange: letters, color: with]
                };
            }
            // SAFETY: there are so many of them.
            for area in unsafe { std::slice::from_raw_parts(areas.as_ptr(), count) } {
                let letters = Rect::new(area.origin.x, area.origin.y, area.size.width, area.size.height);
                cap::draw(rect(cap::around(letters)), look.is_dark, look.is_strong);
            }
        }
    }
);

impl Capped {
    pub fn new(look: Look) -> Retained<Capped> {
        let capped = Capped::alloc().set_ivars(look);
        // SAFETY: a layout manager is made without anything.
        unsafe { msg_send![super(capped), init] }
    }
}
