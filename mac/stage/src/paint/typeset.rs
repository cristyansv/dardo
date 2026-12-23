//! A line of words as the system sets it: where each of its letters stands,
//! and their picture and their outline.

use std::ops::Range;
use std::ptr::{NonNull, null, null_mut};

use freefall_system::Point;
use objc2_core_foundation::{CFArray, CFDictionary, CFRange, CFRetained, CFString, CGAffineTransform, CGPoint};
use objc2_core_graphics::{CGBitmapContextCreateImage, CGContext, CGGlyph, CGImage, CGMutablePath, CGPath};
use objc2_core_text::{CTFont, CTFontSymbolicTraits, CTLine, CTLineTruncationType, CTRun, kCTFontAttributeName};
use objc2_foundation::NSAttributedString;

use super::bitmap::bitmap;
use crate::geometry::Size;

#[derive(Clone)]
pub(crate) struct Typeset(CFRetained<CTLine>);

/// All of them.
const ALL: CFRange = CFRange { location: 0, length: 0 };

impl Typeset {
    pub fn new(text: &NSAttributedString) -> Typeset {
        // SAFETY: a line is made of an attributed text.
        Typeset(unsafe { CTLine::with_attributed_string(text.as_ref()) })
    }

    /// Up to where the next letter would begin.
    pub fn width(&self) -> f64 {
        // SAFETY: the null pointers are for what is not wanted.
        unsafe { self.0.typographic_bounds(null_mut(), null_mut(), null_mut()) }
    }

    /// How far it goes with so many of its letters, as `NSString` counts them.
    pub fn along(&self, letters: usize) -> f64 {
        let (place, width) = (self.place(letters), self.width());
        let along = if letters == 0 {
            0.0
        } else if self.is_from_right() {
            width - place
        } else if place == 0.0 {
            // The system says so inside of the last letter, as before its accent.
            width
        } else {
            place
        };
        along.clamp(0.0, width.max(0.0))
    }

    /// From where to where these of its letters go, as `NSString` counts them.
    /// They look different from those beside them. `None`: none are there.
    pub fn span(&self, letters: Range<usize>) -> Option<Range<f64>> {
        let parts = self.runs().into_iter().filter_map(|run| {
            // SAFETY: there is room for the place of one letter, and each run
            // has one. The null pointers are for what is not wanted.
            let (first, from, long) = unsafe {
                let mut place = CGPoint::ZERO;
                run.positions(CFRange { location: 0, length: 1 }, NonNull::from(&mut place));
                let long = run.typographic_bounds(ALL, null_mut(), null_mut(), null_mut());
                (run.string_range().location, place.x, long)
            };
            letters.contains(&(first as usize)).then_some(from..from + long)
        });
        parts.reduce(|one, other| one.start.min(other.start)..one.end.max(other.end))
    }

    /// Whether it is read from the right to the left.
    pub fn is_from_right(&self) -> bool {
        self.place(0) > 0.0
    }

    /// From its left end to that letter.
    fn place(&self, letter: usize) -> f64 {
        // SAFETY: the null pointer is for what is not wanted.
        unsafe { self.0.offset_for_string_index(letter as isize, null_mut()) }
    }

    /// No longer than that: it ends in the dots when it would be.
    pub fn shortened(&self, width: f64, dots: &Typeset) -> Typeset {
        // SAFETY: both are lines.
        let short = unsafe { self.0.truncated_line(width, CTLineTruncationType::End, Some(&dots.0)) };
        short.map_or_else(|| self.clone(), Typeset)
    }

    /// `at`: where it begins, on the line that its letters stand on.
    /// `is_plain`: without those that have colours of their own.
    pub fn picture(&self, size: Size, at: Point, scale: f64, is_plain: bool) -> CFRetained<CGImage> {
        let context = bitmap(size, scale);
        // As strong as the font has them. The system would add a little.
        CGContext::set_should_smooth_fonts(Some(&context), false);
        for run in self.runs() {
            if is_plain && is_coloured(&run) {
                continue;
            }
            CGContext::set_text_position(Some(&context), at.x, size.h - at.y);
            // SAFETY: the range is all of it.
            unsafe { run.draw(&context, ALL) };
        }
        CGBitmapContextCreateImage(Some(&context)).expect("no memory for a picture")
    }

    /// `at`: as above.
    pub fn outline(&self, at: Point) -> CFRetained<CGPath> {
        let outline = CGMutablePath::new();
        for run in self.runs() {
            // SAFETY: there is room for as many as it has.
            let (glyphs, places) = unsafe {
                let count = run.glyph_count() as usize;
                let (mut glyphs, mut places) = (vec![CGGlyph::default(); count], vec![CGPoint::ZERO; count]);
                run.glyphs(ALL, NonNull::from(glyphs.as_mut_slice()).cast());
                run.positions(ALL, NonNull::from(places.as_mut_slice()).cast());
                (glyphs, places)
            };
            let Some(font) = font_of(&run) else { continue };
            for (glyph, place) in glyphs.into_iter().zip(places) {
                // A font counts upwards.
                let turned = CGAffineTransform {
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: -1.0,
                    tx: at.x + place.x,
                    ty: at.y - place.y,
                };
                // SAFETY: the transform is read while the call lasts, and the
                // null pointer is one that is not wanted.
                unsafe {
                    let letter = font.path_for_glyph(glyph, &turned);
                    CGMutablePath::add_path(Some(&outline), null(), letter.as_deref());
                }
            }
        }
        CGPath::new_copy(Some(&outline)).expect("a path can be copied")
    }

    /// The parts of it that look the same.
    fn runs(&self) -> Vec<CFRetained<CTRun>> {
        // SAFETY: that is what the runs of a line are.
        let runs = unsafe { CFRetained::cast_unchecked::<CFArray<CTRun>>(self.0.glyph_runs()) };
        runs.iter().collect()
    }
}

fn font_of(run: &CTRun) -> Option<CFRetained<CTFont>> {
    // SAFETY: the attributes of a run have names, and this one is its font.
    unsafe {
        let look = CFRetained::cast_unchecked::<CFDictionary<CFString, CTFont>>(run.attributes());
        look.get(kCTFontAttributeName)
    }
}

fn is_coloured(run: &CTRun) -> bool {
    // SAFETY: it only looks at the font.
    let has = |font: CFRetained<CTFont>| unsafe { font.symbolic_traits() };
    font_of(run).is_some_and(|font| has(font).contains(CTFontSymbolicTraits::TraitColorGlyphs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::answer::Run;
    use crate::paint::words::{Style, Words};
    use crate::theme::WHITE;

    fn set(text: &str) -> Typeset {
        Words::new(text, Style::Large, WHITE).typeset().clone()
    }

    /// How far the line goes after each of its letters.
    fn places(text: &str) -> Vec<f64> {
        let line = set(text);
        let ends = text.chars().scan(0, |units, letter| {
            *units += letter.len_utf16();
            Some(*units)
        });
        ends.map(|units| line.along(units)).collect()
    }

    #[test]
    fn letters_come_in_the_order_they_are_read_in() {
        for text in [
            "office, fluffy ->",
            "cafe\u{301} N\u{303}andu\u{301}",
            "👩\u{200d}👩\u{200d}👧 yes 🇪🇸 ok ❤️",
            "Open файл, λόγος, 文件 です",
            "שלום עולם",
            "مرحبا بالعالم",
            "",
        ] {
            let places = places(text);
            assert!(places.windows(2).all(|pair| pair[0] <= pair[1]), "{text}: {places:?}");
            let (last, width) = (places.last().copied().unwrap_or(0.0), set(text).width());
            assert!((last - width).abs() < 0.01, "{text}: {last} {width}");
            assert_eq!(set(text).along(0), 0.0, "{text}");
        }
        assert!(set("שלום").is_from_right() && !set("Open").is_from_right());
    }

    #[test]
    fn a_letter_stands_where_the_whole_line_has_it() {
        let alone = set("A").width();
        assert!(places("AV")[0] < alone - 0.5, "they stand closer together");
        let [e, whole] = places("e\u{301}")[..] else {
            panic!("two")
        };
        assert!(e == 0.0 || e == whole, "an accent has no place of its own: {e}");
        let family = places("👩\u{200d}👩\u{200d}👧");
        assert!(
            family.iter().all(|place| *place == 0.0 || *place == family[4]),
            "{family:?}"
        );
        assert!(set("open ").width() > set("open").width() + 3.0, "a space counts");
    }

    #[test]
    fn what_stands_out_is_found_where_it_stands() {
        for text in [
            "It is at |four|, with Ana.",
            "|Ana| and Bo",
            "Quedan |214 correos|",
            // In a line that is read from the right, a number is not.
            "הפגישה ב־|16:00|, בחדר",
        ] {
            let pieces: Vec<&str> = text.split('|').collect();
            let run = |(n, text): (usize, &&str)| Run {
                text: (*text).to_owned(),
                bold: n == 1,
                ..Run::default()
            };
            let runs: Vec<Run> = pieces.iter().enumerate().map(run).collect();
            let set = |runs: &[Run]| Words::marked(runs, Style::Large, WHITE, WHITE).typeset().clone();
            let units = |text: &str| text.encode_utf16().count();
            let (line, first) = (set(&runs), units(pieces[0]));
            let span = line.span(first..first + units(pieces[1])).unwrap();
            let alone = set(&runs[1..2]).width();
            assert!(
                (span.end - span.start - alone).abs() < 1.0,
                "{text}: {span:?} and not {alone}"
            );
            let from = if line.is_from_right() {
                line.width() - span.end
            } else {
                span.start
            };
            let before = set(&runs[..1]).width();
            assert!((from - before).abs() < 1.0, "{text}: {span:?} and not after {before}");
        }
        assert_eq!(set("Nothing").span(3..3), None);
    }

    #[test]
    fn what_is_too_long_ends_in_dots() {
        let words = Words::new("Move the messages from last year", Style::Large, WHITE);
        let whole = words.typeset().width();
        let short = words.fitted(120.0).width();
        assert!(short > 90.0 && short <= 120.0, "{short}");
        assert_eq!(words.fitted(whole).width(), whole);
        assert_eq!(words.fitted(5.0).width(), whole, "not even the dots fit");
    }

    #[test]
    fn the_signs_of_keys_are_of_one_kind_and_as_high_as_our_capitals() {
        for style in [Style::Body, Style::Code] {
            let capitals = style.letters().capitals();
            let keys = Words::new("⌃⌥⇧⌘⏎↩⇥⌫⎋", style, WHITE);
            // SAFETY: it only looks at the font.
            let name = |run| unsafe { font_of(run).expect("it has one").post_script_name() }.to_string();
            let names: Vec<String> = keys.typeset().runs().iter().map(|run| name(run)).collect();
            assert!(names.iter().all(|name| !name.contains("Geist")), "{style:?}: {names:?}");
            for key in ["⌥", "⇧", "⌘", "⏎"] {
                let line = Words::new(key, style, WHITE).typeset().outline(Point::default());
                let area = CGPath::path_bounding_box(Some(&line));
                assert!(
                    (area.min().y + capitals).abs() < 0.6 && area.max().y.abs() < 0.6,
                    "{style:?} {key}: {area:?}"
                );
            }
        }
    }
}
