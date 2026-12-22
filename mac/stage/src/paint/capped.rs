//! How a text is laid out: evenly, and its code on small caps of glass.

use std::ptr::NonNull;

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_app_kit::{
    NSBackgroundColorAttributeName, NSColor, NSLayoutManager, NSLayoutManagerDelegate, NSParagraphStyle,
    NSParagraphStyleAttributeName, NSTextContainer, NSTrackingAttributeName,
};
use objc2_core_graphics::CGPath;
use objc2_foundation::{
    NSAttributedString, NSMutableAttributedString, NSNumber, NSObjectProtocol, NSRange, NSRect, ns_string,
};

use super::canvas::Canvas;
use super::cap::{self, HIGH, SIDE};
use super::place::rect;
use super::typeset::Typeset;
use super::words::colour;
use crate::theme::Look;

/// Between a cap and what is beside it.
const APART: f64 = 2.0;

/// What they are asked for with. It is only a sign: a cap has its own colours.
fn sign(look: Look) -> Retained<NSColor> {
    colour(look.sunken())
}

/// The letters there stand so far down from the top of their lines, whatever
/// fonts they are from.
pub(crate) fn stand(text: &NSMutableAttributedString, letters: NSRange, down: f64) {
    // SAFETY: the value is of the kind that is read, and the range is inside
    // of the text.
    unsafe { text.addAttribute_value_range(ns_string!("Stands"), &NSNumber::new_f64(down), letters) };
}

/// The letters there get a cap, and room for it at their sides.
pub(crate) fn put_on_a_cap(text: &NSMutableAttributedString, letters: NSRange, look: Look) {
    let air = air(text, letters);
    let before = letters.location.checked_sub(1);
    let ends = before
        .map(|before| (before, air[0]))
        .into_iter()
        .chain([(letters.end() - 1, air[1])]);
    // SAFETY: the values are of the kinds that these attributes take, and all
    // places are inside of the text.
    unsafe {
        text.addAttribute_value_range(NSBackgroundColorAttributeName, &sign(look), letters);
        for (last, air) in ends {
            let room = NSNumber::new_f64(APART + SIDE - air);
            text.addAttribute_value_range(NSTrackingAttributeName, &room, NSRange::new(last, 1));
        }
    }
}

/// What is free in the room of the first letter before its ink, and in that of
/// the last one after it.
fn air(text: &NSAttributedString, letters: NSRange) -> [f64; 2] {
    let line = Typeset::new(&text.attributedSubstringFromRange(letters));
    let ink = CGPath::path_bounding_box(Some(&line.outline(Point::default())));
    [ink.min().x, line.width() - ink.max().x]
}

define_class!(
    // SAFETY: a layout manager may have subclasses, and this one is not
    // dropped in a way of its own.
    #[unsafe(super(NSLayoutManager))]
    #[ivars = Canvas]
    /// It knows the caps of a text, and paints them.
    pub(crate) struct Capped;

    unsafe impl NSObjectProtocol for Capped {}

    unsafe impl NSLayoutManagerDelegate for Capped {
        #[unsafe(method(layoutManager:shouldSetLineFragmentRect:lineFragmentUsedRect:baselineOffset:inTextContainer:forGlyphRange:))]
        fn line(
            &self,
            _layout: &NSLayoutManager,
            mut line: NonNull<NSRect>,
            mut used: NonNull<NSRect>,
            mut stands: NonNull<f64>,
            _in: &NSTextContainer,
            glyphs: NSRange,
        ) -> bool {
            let set = self.stands(glyphs.location);
            if let Some([high, down]) = set {
                // SAFETY: all of them are lent for this call, to be changed.
                let (line, used, stands) = unsafe { (line.as_mut(), used.as_mut(), stands.as_mut()) };
                *stands = used.min().y - line.min().y + down;
                line.size.height += high - used.size.height;
                used.size.height = high;
            }
            set.is_some()
        }
    }

    impl Capped {
        #[unsafe(method(fillBackgroundRectArray:count:forCharacterRange:color:))]
        fn fill(&self, areas: NonNull<NSRect>, count: usize, letters: NSRange, with: &NSColor) {
            let canvas = *self.ivars();
            if *with != *sign(canvas.look) {
                // What is selected is painted like this too.
                // SAFETY: with what it was called with.
                return unsafe {
                    msg_send![super(self), fillBackgroundRectArray: areas, count: count, forCharacterRange: letters, color: with]
                };
            }
            // SAFETY: there are so many of them.
            let areas = unsafe { std::slice::from_raw_parts(areas.as_ptr(), count) };
            for (n, area) in areas.iter().enumerate() {
                let around = self.around(*area, letters, n + 1 == areas.len());
                cap::draw(rect(around), canvas.look.is_dark, canvas.look.is_strong);
            }
        }
    }
);

impl Capped {
    pub fn new(canvas: Canvas) -> Retained<Capped> {
        let capped = Capped::alloc().set_ivars(canvas);
        // SAFETY: a layout manager is made without anything.
        let capped: Retained<Capped> = unsafe { msg_send![super(capped), init] };
        capped.setDelegate(Some(ProtocolObject::from_ref(&*capped)));
        capped
    }

    /// How high the line of a letter is, and how far down it stands there.
    fn stands(&self, glyph: usize) -> Option<[f64; 2]> {
        let letter = self.characterIndexForGlyphAtIndex(glyph);
        // SAFETY: the text lives as long as its layout.
        let text = unsafe { self.textStorage() }?;
        // SAFETY: the null pointer is for what is not wanted, and the letter
        // is one of the text.
        let its = |name| unsafe { text.attribute_atIndex_effectiveRange(name, letter, std::ptr::null_mut()) };
        // SAFETY: a constant of AppKit.
        let style = its(unsafe { NSParagraphStyleAttributeName })?;
        let high = style.downcast_ref::<NSParagraphStyle>()?.minimumLineHeight();
        let down = its(ns_string!("Stands"))?.downcast_ref::<NSNumber>()?.doubleValue();
        Some([high, down])
    }

    /// The cap of the letters in that area. `is_end`: the last of them has the
    /// room after it.
    fn around(&self, area: NSRect, letters: NSRange, is_end: bool) -> Rect {
        // SAFETY: the text lives as long as its layout.
        let text = unsafe { self.textStorage() };
        let before = text.map_or(0.0, |text| air(&text, letters)[0]);
        let after = if is_end { -APART } else { SIDE - before };
        let canvas = self.ivars();
        let left = canvas.pixel(area.min().x + before - SIDE);
        let right = canvas.pixel(area.max().x + after);
        let top = canvas.pixel(area.mid().y - HIGH / 2.0);
        Rect::new(left, top, right - left, HIGH)
    }
}
