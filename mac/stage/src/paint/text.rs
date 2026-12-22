//! A text for who paints with AppKit: laid out in a room, and painted where
//! one wants it. What is between backticks in it is a key or code, and lies on
//! a cap.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSColor, NSFont, NSForegroundColorAttributeName, NSGraphicsContext, NSLineBreakMode, NSLineBreakStrategy,
    NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextAlignment, NSTextContainer, NSTextStorage,
    NSWritingDirection,
};
use objc2_core_graphics::CGContext;
use objc2_foundation::{NSMutableAttributedString, NSNotFound, NSPoint, NSRange, NSRect, NSSize};

use super::cap::HIGH;
use super::capped::{Capped, put_on_a_cap, stand};
use super::pixels::Pixels;
use super::typeset::Typeset;
use crate::lettering::{self, Letters};
use crate::signs::signs;
use crate::theme::Look;

/// More than there is of any screen.
const ENDLESS: f64 = 1e6;
/// From a line with a cap to the next one.
const CAPPED: f64 = HIGH + 2.0;

/// How a text is set.
pub struct Setting<'a> {
    pub letters: Letters,
    pub font: &'a NSFont,
    pub ink: &'a NSColor,
    /// It goes on in the next line. Otherwise it ends in dots where its room
    /// does.
    pub wraps: bool,
    pub is_dark: bool,
    /// Increase Contrast.
    pub is_strong: bool,
}

pub struct Text {
    lines: Retained<Capped>,
    room: Retained<NSTextContainer>,
    /// Its lines do not keep it.
    _text: Retained<NSTextStorage>,
    pitch: f64,
    base: f64,
}

impl Text {
    /// `width`: of its room.
    pub fn new(words: &str, how: &Setting, width: f64) -> Text {
        let mut words = signs(words);
        if !how.wraps {
            words = words.replace('\n', " ");
        }
        let parts = parts(&words);
        let has_caps = parts.iter().any(|(_, is_code)| *is_code);
        let letters = Letters {
            pitch: how.letters.pitch.max(if has_caps { CAPPED } else { 0.0 }),
            ..how.letters
        };
        let set = NSMutableAttributedString::new();
        let mut codes = vec![];
        for (part, is_code) in parts {
            let start = set.length();
            let part = match is_code {
                true => lettering::written(part, lettering::CODE, &lettering::code()),
                false => lettering::written(part, letters, how.font),
            };
            set.appendAttributedString(&part);
            if is_code {
                codes.push(NSRange::new(start, set.length() - start));
            }
        }
        let all = NSRange::new(0, set.length());
        let style = NSMutableParagraphStyle::new();
        style.setMinimumLineHeight(letters.pitch);
        style.setMaximumLineHeight(letters.pitch);
        style.setLineBreakStrategy(NSLineBreakStrategy::PushOut);
        if Typeset::new(&set).is_from_right() {
            reads_from_the_right(&style);
        }
        if !how.wraps {
            style.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            // All of a list begin at the same edge, and have their letters
            // as far apart.
            style.setAlignment(NSTextAlignment::Left);
            style.setTighteningFactorForTruncation(0.0);
        }
        // SAFETY: the values are what these names ask for, and the range is
        // all of the text.
        unsafe {
            set.addAttribute_value_range(NSForegroundColorAttributeName, how.ink, all);
            set.addAttribute_value_range(NSParagraphStyleAttributeName, &style, all);
        }
        stand(&set, all, letters.base());
        for code in codes {
            put_on_a_cap(&set, code);
        }

        let text = NSTextStorage::new();
        text.setAttributedString(&set);
        let lines = Capped::new(Look {
            is_dark: how.is_dark,
            is_strong: how.is_strong,
            ..Look::default()
        });
        let room = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(width, ENDLESS));
        room.setLineFragmentPadding(0.0);
        if !how.wraps {
            room.setMaximumNumberOfLines(1);
            room.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        }
        lines.addTextContainer(&room);
        text.addLayoutManager(&lines);
        lines.ensureLayoutForTextContainer(&room);
        Text {
            lines,
            room,
            _text: text,
            pitch: letters.pitch,
            base: letters.base(),
        }
    }

    /// On one line, however long that is.
    pub fn width(words: &str, how: &Setting) -> f64 {
        let how = Setting { wraps: false, ..*how };
        Text::new(words, &how, ENDLESS).size().width
    }

    pub fn size(&self) -> NSSize {
        let used = self.lines.usedRectForTextContainer(&self.room).size;
        NSSize::new(used.width, used.height.max(self.pitch))
    }

    /// What its first letters stand on, from its top.
    pub fn base(&self) -> f64 {
        self.base
    }

    /// Whether there was no room for all of it.
    pub fn is_cut(&self) -> bool {
        self.lines.numberOfGlyphs() > 0 && {
            let gone = self.lines.truncatedGlyphRangeInLineFragmentForGlyphAtIndex(0);
            gone.location != NSNotFound as usize
        }
    }

    /// In a view that counts from its top. `at`: its top left corner.
    pub fn paint(&self, at: NSPoint) {
        letters_as_they_are();
        // All of its lines are whole points apart.
        let top = Pixels::here().down(at.y + self.base) - self.base;
        let (at, all) = (
            NSPoint::new(at.x, top),
            self.lines.glyphRangeForTextContainer(&self.room),
        );
        self.lines.drawBackgroundForGlyphRange_atPoint(all, at);
        self.lines.drawGlyphsForGlyphRange_atPoint(all, at);
    }

    /// Its line in the middle of the height of a room.
    pub fn paint_in(&self, room: NSRect) {
        self.paint(NSPoint::new(room.origin.x, room.mid().y - self.pitch / 2.0));
    }
}

/// It begins there too.
pub(super) fn reads_from_the_right(style: &NSMutableParagraphStyle) {
    style.setBaseWritingDirection(NSWritingDirection::RightToLeft);
    style.setAlignment(NSTextAlignment::Right);
}

/// Those painted next with AppKit are as strong as their font has them. The
/// system would add a little.
pub fn letters_as_they_are() {
    if let Some(context) = NSGraphicsContext::currentContext() {
        CGContext::set_should_smooth_fonts(Some(&context.CGContext()), false);
    }
}

/// As it is read aloud.
pub fn spoken(words: &str) -> String {
    parts(words).into_iter().map(|(part, _)| part).collect()
}

/// Its words, and whether they are code. A backtick that has no other is a
/// sign as any other.
fn parts(words: &str) -> Vec<(&str, bool)> {
    let mut parts = vec![];
    let mut rest = words;
    while let Some((before, (code, after))) = rest
        .split_once('`')
        .and_then(|(before, after)| Some((before, after.split_once('`')?)))
    {
        parts.extend([(before, false), (code, true)]);
        rest = after;
    }
    parts.push((rest, false));
    parts.retain(|(part, _)| !part.is_empty());
    parts
}

#[cfg(test)]
mod tests {
    use objc2_core_graphics::{CGBitmapContextGetBytesPerRow, CGBitmapContextGetData};

    use super::super::bitmap::bitmap;
    use super::*;
    use crate::geometry::Size;
    use crate::lettering::{BODY, SMALL, TITLE, Weight, font};

    const LETTERS: [Letters; 3] = [TITLE, BODY, SMALL];

    fn how(letters: Letters, wraps: bool, tell: impl Fn(&Setting) -> Text) -> Text {
        tell(&Setting {
            letters,
            font: &font(letters, Weight::Regular, false),
            ink: &NSColor::whiteColor(),
            wraps,
            is_dark: true,
            is_strong: false,
        })
    }

    fn line(words: &str, letters: Letters, width: f64) -> Text {
        how(letters, false, |how| Text::new(words, how, width))
    }

    fn lines(words: &str, letters: Letters, width: f64) -> Text {
        how(letters, true, |how| Text::new(words, how, width))
    }

    fn room(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    /// How strong the ink of each pixel is, row by row, when it is painted in
    /// the middle of that room.
    fn painted(text: &Text, room: NSRect, scale: f64) -> Vec<Vec<u8>> {
        let size = Size::new(400.0, 100.0);
        let context = bitmap(size, scale);
        NSGraphicsContext::saveGraphicsState_class();
        CGContext::translate_ctm(Some(&context), 0.0, size.h);
        CGContext::scale_ctm(Some(&context), 1.0, -1.0);
        let here = NSGraphicsContext::graphicsContextWithCGContext_flipped(&context, true);
        NSGraphicsContext::setCurrentContext(Some(&here));
        text.paint_in(room);
        NSGraphicsContext::restoreGraphicsState_class();
        let row = CGBitmapContextGetBytesPerRow(Some(&context));
        let high = (size.h * scale) as usize;
        // SAFETY: the bitmap is as large as it says, and there for as long as
        // its context.
        let all = unsafe {
            let data = CGBitmapContextGetData(Some(&context)).cast::<u8>();
            std::slice::from_raw_parts(data, row * high)
        };
        let ink = |row: &[u8]| row.chunks(4).map(|pixel| pixel[3]).collect();
        all.chunks(row).map(ink).collect()
    }

    /// From the first of them with ink to the last one, in points.
    fn ink(has_ink: impl Iterator<Item = bool>, scale: f64) -> [f64; 2] {
        let places: Vec<usize> = has_ink.enumerate().filter(|(_, has)| *has).map(|(at, _)| at).collect();
        [places[0], places[places.len() - 1] + 1].map(|at| at as f64 / scale)
    }

    fn rows(painted: &[Vec<u8>], scale: f64) -> [f64; 2] {
        ink(painted.iter().map(|row| row.iter().any(|ink| *ink > 90)), scale)
    }

    #[test]
    fn capitals_are_in_the_middle_of_their_room_and_on_pixels() {
        for letters in LETTERS {
            for scale in [1.0, 2.0] {
                for (y, high) in [(20.0, 24.0), (20.0, 28.0), (20.5, 29.0), (20.0, 30.5)] {
                    let room = room(10.0, y, 300.0, high);
                    let [top, bottom] = rows(&painted(&line("HE", letters, 300.0), room, scale), scale);
                    let off = (top + bottom) / 2.0 - room.mid().y;
                    assert!(
                        off.abs() <= 0.76 / scale,
                        "{letters:?} in {high} at {scale}: {top} {bottom}"
                    );
                }
            }
        }
    }

    #[test]
    fn what_is_cut_is_set_like_the_rest_of_a_list() {
        let words = "Find the cheapest train to Valencia on Friday";
        let all = line(words, BODY, 380.0);
        // Two that have hardly less room than they need, and one with half.
        for width in [all.size().width - 2.0, all.size().width - 8.0, 150.0] {
            let cut = line(words, BODY, width);
            assert!(cut.is_cut(), "{width}");
            let [all, cut] = [&all, &cut].map(|text| painted(text, room(0.0, 0.0, 380.0, 21.0), 2.0));
            let before_the_dots = 2 * (width as usize - 30);
            let is_same = all
                .iter()
                .zip(&cut)
                .all(|(all, cut)| all[..before_the_dots] == cut[..before_the_dots]);
            assert!(is_same, "{width}");
        }
    }

    #[test]
    fn all_lines_are_as_far_apart_whatever_is_in_them() {
        for letters in LETTERS {
            let words = "Open 你好，世界 and नमस्ते दुनिया, 안녕하세요, 👍🏽 and مرحبا بالعالم. ";
            let one = line(words, letters, 380.0);
            assert_eq!(one.size().height, letters.pitch, "{letters:?}");
            let many = lines(&words.repeat(4), letters, 380.0).size().height;
            assert_eq!(many % letters.pitch, 0.0, "{letters:?}: {many}");
            let keys = lines("Hold `⌃Space`, or press `Esc` twice to stop it", letters, 120.0);
            let pitch = letters.pitch.max(20.0);
            assert_eq!(keys.size().height % pitch, 0.0, "one cap does not touch the next");
        }
    }

    #[test]
    fn a_key_has_a_cap_and_touches_nothing_beside_it() {
        for scale in [1.0, 2.0] {
            let text = line("Hold (`⌃Space`), or `Esc`.", BODY, 380.0);
            let painted = painted(&text, room(10.0, 40.0, 380.0, 21.0), scale);
            let is_clear = |x: usize| painted.iter().all(|row| row[x] == 0);
            // No letter has ink as far up and down as a cap has at once.
            let is_cap = |x: usize| {
                let row = |down: f64| painted[((50.5 + down) * scale) as usize][x];
                row(HIGH / 2.0 - 2.0) > 0 && row(2.0 - HIGH / 2.0) > 0
            };
            let edges: Vec<usize> = (1..painted[0].len()).filter(|x| is_cap(*x) != is_cap(x - 1)).collect();
            let [from, to, other, end] = edges[..] else {
                panic!("two caps at {scale}: {edges:?}")
            };
            // Its corners are round: there it is a point smaller.
            let point = scale as usize;
            let before = |edge: usize| edge - 2 * point - 1..edge - point - 1;
            let after = |edge: usize| edge + point + 1..edge + 2 * point + 1;
            for (free, name) in [
                (before(from), "(["),
                (after(to), "])"),
                (before(other), " ["),
                (after(end), "]."),
            ] {
                assert!(free.clone().all(is_clear), "{name} at {scale}: {free:?}");
            }
        }
    }

    #[test]
    fn what_has_no_room_ends_in_dots() {
        let words = "Find the cheapest train to Valencia on Friday";
        let whole = how(BODY, false, |how| {
            let width = Text::width(words, how);
            Text::new(words, how, width.ceil() + 1.0)
        });
        assert!(!whole.is_cut());
        let short = line(words, BODY, 120.0);
        assert!(short.is_cut() && short.size().width <= 120.0, "{:?}", short.size());
        assert!(!lines(words, BODY, 120.0).is_cut(), "it goes on in the next line");
        assert!(!line("", BODY, 120.0).is_cut());
        assert_eq!(line("", BODY, 120.0).size().height, BODY.pitch);
        assert_eq!(line("one\ntwo", BODY, 120.0).size().height, BODY.pitch);
    }

    #[test]
    fn what_is_read_from_the_right_begins_there_unless_it_is_one_of_a_list() {
        let left = |text: &Text| {
            let painted = painted(text, room(0.0, 40.0, 300.0, 21.0), 2.0);
            let columns = (0..painted[0].len()).map(|x| painted.iter().any(|row| row[x] > 90));
            ink(columns, 2.0)[0]
        };
        assert!(left(&lines("مرحبا بالعالم", BODY, 300.0)) > 150.0);
        assert!(left(&line("مرحبا بالعالم", BODY, 300.0)) < 5.0);
        assert!(left(&lines("Open it", BODY, 300.0)) < 5.0);
    }

    #[test]
    fn only_a_pair_of_backticks_says_that_it_is_code() {
        assert_eq!(
            parts("Hold `⌃Space` or ``x"),
            [("Hold ", false), ("⌃Space", true), (" or ", false), ("x", false)]
        );
        assert_eq!(parts("it`s"), [("it`s", false)]);
        assert_eq!(parts(""), []);
        assert_eq!(spoken("Press `Esc` twice"), "Press Esc twice");
    }
}
