//! The letters of a text that have a line under them.

use std::ops::Range;
use std::ptr::null_mut;

use objc2::DowncastTarget;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSFont, NSFontAttributeName, NSLayoutManager, NSParagraphStyle, NSParagraphStyleAttributeName, NSTextStorage,
    NSWritingDirection,
};
use objc2_foundation::{NSAttributedString, NSMutableAttributedString, NSNumber, NSRange, NSString, ns_string};

use crate::underline::Underline;

/// What they are found by.
fn sign() -> &'static NSString {
    ns_string!("Underlined")
}

/// Those there get one. `capitals`: how high theirs are.
pub(crate) fn underline(text: &NSMutableAttributedString, letters: NSRange, capitals: f64) {
    // SAFETY: the value is of the kind that is read, and the range is inside
    // of the text.
    unsafe { text.addAttribute_value_range(sign(), &NSNumber::new_f64(capitals), letters) };
}

/// The lines under a text that is laid out. A part that goes on in the next
/// line of it has one in each.
pub(crate) fn underlines(layout: &NSLayoutManager) -> Vec<Underline> {
    // SAFETY: the text lives as long as its layout.
    let Some(text) = (unsafe { layout.textStorage() }) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    let mut at = 0;
    while at < text.length() {
        let mut letters = NSRange::default();
        let all = NSRange::new(0, text.length());
        // SAFETY: the place is inside of the text, and the range is lent.
        let capitals = unsafe { text.attribute_atIndex_longestEffectiveRange_inRange(sign(), at, &mut letters, all) };
        at = letters.end();
        if let Some(capitals) = capitals.and_then(|height| height.downcast::<NSNumber>().ok()) {
            let is_from_right = is_from_right(&text, letters.location);
            let parts = parts(layout, &text, letters).into_iter();
            lines.extend(parts.map(|part| {
                // SAFETY: the null pointer is for what is not wanted.
                let line = unsafe { layout.lineFragmentRectForGlyphAtIndex_effectiveRange(part.location, null_mut()) };
                let base = line.origin.y + layout.locationForGlyphAtIndex(part.location).y;
                let ends = ends(layout, &text, part);
                let ends = line.origin.x + ends.start..line.origin.x + ends.end;
                Underline::new(ends, base, capitals.doubleValue(), is_from_right)
            }));
        }
    }
    lines
}

/// As they break into lines, as glyphs and without the space that a line ends
/// with.
fn parts(layout: &NSLayoutManager, text: &NSTextStorage, letters: NSRange) -> Vec<NSRange> {
    let string = text.string();
    let mut parts = Vec::new();
    let mut from = letters.location;
    while from < letters.end() {
        let glyph = layout.glyphIndexForCharacterAtIndex(from);
        let mut glyphs = NSRange::default();
        // SAFETY: the range is lent, and the null pointer is for what is not
        // wanted.
        let line = unsafe {
            layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, &mut glyphs);
            layout.characterRangeForGlyphRange_actualGlyphRange(glyphs, null_mut())
        };
        let end = line.end().min(letters.end());
        let is_space = |at: usize| matches!(string.characterAtIndex(at), 0x09 | 0x0a | 0x20 | 0xa0);
        let last = (from..end).rev().find(|at| !is_space(*at));
        if let Some(last) = last {
            let shown = NSRange::new(from, last + 1 - from);
            // SAFETY: as above.
            parts.push(unsafe { layout.glyphRangeForCharacterRange_actualCharacterRange(shown, null_mut()) });
        }
        from = end.max(from + 1);
    }
    parts
}

/// From where to where they go on their line. The system has a rectangle for
/// that, and it is too wide where words are read from the right.
fn ends(layout: &NSLayoutManager, text: &NSAttributedString, glyphs: NSRange) -> Range<f64> {
    let ends = (glyphs.location..glyphs.end()).map(|glyph| {
        let left = layout.locationForGlyphAtIndex(glyph).x;
        // SAFETY: a constant of AppKit.
        let font: Option<Retained<NSFont>> = attribute(
            text,
            unsafe { NSFontAttributeName },
            layout.characterIndexForGlyphAtIndex(glyph),
        );
        let long = font.map_or(0.0, |font| {
            font.advancementForCGGlyph(layout.CGGlyphAtIndex(glyph)).width
        });
        left..left + long
    });
    let ends = ends.reduce(|one, other| one.start.min(other.start)..one.end.max(other.end));
    ends.unwrap_or_default()
}

fn is_from_right(text: &NSAttributedString, letter: usize) -> bool {
    // SAFETY: a constant of AppKit.
    let style: Option<Retained<NSParagraphStyle>> = attribute(text, unsafe { NSParagraphStyleAttributeName }, letter);
    style.is_some_and(|style| style.baseWritingDirection() == NSWritingDirection::RightToLeft)
}

/// What the text has there of that name. `None`: also when it is of another
/// kind.
fn attribute<T: DowncastTarget>(text: &NSAttributedString, name: &NSString, letter: usize) -> Option<Retained<T>> {
    // SAFETY: the letter is one of the text, and the null pointer is for what
    // is not wanted.
    let value = unsafe { text.attribute_atIndex_effectiveRange(name, letter, null_mut()) };
    value.and_then(|value| value.downcast().ok())
}
