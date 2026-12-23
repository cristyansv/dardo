//! A part of a list: a sign that says how far it is, its words, and the line
//! through them once it is done.

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::canvas::{Canvas, colour};
use super::outline::Outline;
use super::parts::sign;
use super::place::rect;
use super::words::{Style, Words};
use crate::answer::Run;
use crate::breaking::balanced;
use crate::geometry::Size;
use crate::lettering::BODY;
use crate::plan::Part;
use crate::theme::WHITE;

const SIGN: Size = Size::new(16.0, 16.0);
/// From there to the words.
const GAP: f64 = 10.0;
/// The line goes through the middle of the small letters, in shares of their
/// size over what they stand on.
const THROUGH: f64 = 0.28;
const THICK: f64 = 1.0;

pub(crate) struct Entry {
    pub layer: Retained<CALayer>,
    pub size: Size,
    canvas: Canvas,
    /// The words break as they do when they are the widest: none of them moves
    /// when it is their turn.
    lines: Vec<String>,
    /// The sign is at the right, where the words begin.
    is_from_right: bool,
    looks: Option<Part>,
}

impl Entry {
    /// `most`: so many lines. What does not fit there ends in dots.
    pub fn new(canvas: Canvas, text: &str, wide: f64, most: usize, is_from_right: bool) -> Entry {
        let room = wide - SIGN.w - GAP;
        let mut lines = balanced(text, room, |text, room| words(canvas, text, Part::Now).lines(room));
        let rest = lines.split_off(lines.len().min(most) - 1).concat();
        lines.push(rest);
        let size = Size::new(wide, lines.len() as f64 * BODY.pitch);
        let layer = canvas.group();
        layer.setFrame(rect(size.at(0.0, 0.0)));
        Entry {
            layer,
            size,
            canvas,
            lines,
            is_from_right,
            looks: None,
        }
    }

    /// Returns whether it looked different before.
    pub fn look(&mut self, part: Part) -> bool {
        if self.looks.replace(part) == Some(part) {
            return false;
        }
        // SAFETY: nobody else changes them.
        unsafe { self.layer.setSublayers(None) };
        let middle = (BODY.pitch - SIGN.h) / 2.0;
        self.layer
            .addSublayer(&self.sign(part, self.side(SIGN.at(0.0, middle))));
        for (n, line) in self.lines.iter().enumerate() {
            let words = words(self.canvas, line, part);
            let size = words.line(self.size.w - SIGN.w - GAP);
            let area = self.side(size.at(SIGN.w + GAP, n as f64 * BODY.pitch));
            self.layer.addSublayer(&self.canvas.line(&words, area));
            if part == Part::Done {
                self.layer.addSublayer(&self.through(area));
            }
        }
        true
    }

    /// The same place, seen from where one begins to read.
    fn side(&self, area: Rect) -> Rect {
        match self.is_from_right {
            true => Rect {
                x: self.size.w - area.right(),
                ..area
            },
            false => area,
        }
    }

    fn sign(&self, part: Part, area: Rect) -> Retained<CALayer> {
        let (canvas, ink) = (self.canvas, self.canvas.look.pale());
        match part {
            Part::Done => {
                let at = |x: f64, y: f64| Point::new(area.x + x, area.y + y);
                let check = Outline::new()
                    .start(at(3.0, 8.5))
                    .line(at(6.5, 12.0))
                    .line(at(13.0, 4.5));
                canvas.stroke(check.path(), ink, 1.75).into_super()
            }
            Part::Now => sign(canvas, area, None),
            Part::ToCome => {
                let ring = Outline::new().oval(area.grown(-1.75));
                canvas.stroke(ring.path(), ink, 1.5).into_super()
            }
        }
    }

    fn through(&self, words: Rect) -> Retained<CALayer> {
        let canvas = self.canvas;
        let line = canvas.group();
        line.setBackgroundColor(Some(&colour(canvas.look.pale())));
        let y = words.y + BODY.base() - THROUGH * BODY.points - THICK / 2.0;
        line.setFrame(rect(canvas.sharp(Rect::new(words.x, y, words.w, THICK))));
        line
    }
}

/// Whether one reads it from the right to the left.
pub(crate) fn is_from_right(text: &str) -> bool {
    Words::new(text, Style::Body, WHITE).typeset().is_from_right()
}

fn words(canvas: Canvas, text: &str, part: Part) -> Words {
    let look = canvas.look;
    let run = Run {
        text: text.trim_end().to_owned(),
        bold: part == Part::Now,
        ..Run::default()
    };
    let ink = match part {
        Part::Done => look.pale(),
        _ => look.answer(),
    };
    Words::marked(&[run], Style::Body, ink, look.stressed())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::colour::Colour;
    use crate::paint::coloured;
    use crate::theme::Look;

    const WIDE: f64 = 300.0;

    fn entry(text: &str, most: usize, part: Part) -> Entry {
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: Some(Duration::ZERO),
        };
        let mut entry = Entry::new(canvas, text, WIDE, most, is_from_right(text));
        assert!(entry.look(part) && !entry.look(part), "it is painted once");
        entry
    }

    /// Its sign, which is at the left or at the right, and the rest.
    fn halves(entry: &Entry, is_from_right: bool) -> [Vec<Vec<[u8; 4]>>; 2] {
        let (pixels, wide) = coloured(&entry.layer, entry.size, 2.0);
        let sign = (SIGN.w * 2.0) as usize;
        let [left, right] = [sign, wide - sign].map(|at| {
            let rows = pixels.chunks(wide).map(|row| row.split_at(at));
            rows.map(|(left, right)| [left.to_vec(), right.to_vec()])
                .collect::<Vec<_>>()
        });
        let side = |rows: Vec<[Vec<_>; 2]>, n: usize| rows.into_iter().map(|row| row[n].clone()).collect();
        match is_from_right {
            true => [side(right.clone(), 1), side(right, 0)],
            false => [side(left.clone(), 0), side(left, 1)],
        }
    }

    /// The most pixels of one row that have that ink.
    fn longest(rows: &[Vec<[u8; 4]>], ink: Colour) -> f64 {
        let ink = [ink.b, ink.g, ink.r, 1.0].map(|part| (part * 255.0).round() as u8);
        let inked = |row: &Vec<[u8; 4]>| row.iter().filter(|pixel| **pixel == ink).count();
        rows.iter().map(inked).max().unwrap() as f64 / 2.0
    }

    #[test]
    fn each_part_says_how_far_it_is() {
        let look = Look::default();
        let text = "Find the invoice";
        let wide = Words::new(text, Style::Body, WHITE).typeset().width();
        let signs = [
            (Part::Done, look.pale(), wide),
            (Part::Now, look.stressed(), 0.0),
            (Part::ToCome, look.answer(), 0.0),
        ]
        .map(|(part, ink, line)| {
            let [sign, words] = halves(&entry(text, 2, part), false);
            let longest = longest(&words, ink);
            match line {
                0.0 => assert!(longest > 4.0 && longest < wide / 2.0, "{part:?}: {longest}"),
                _ => assert!((longest - line).abs() < 2.0, "{part:?}: {longest} of {line}"),
            }
            assert!(sign.iter().flatten().any(|[.., covered]| *covered > 200), "{part:?}");
            sign
        });
        assert!(signs[0] != signs[1] && signs[1] != signs[2] && signs[0] != signs[2]);
    }

    #[test]
    fn a_long_one_has_no_more_lines_than_it_may() {
        let text = "Look for the mails that Ana has sent since Monday, and open the one with the invoice of November";
        for most in [1, 2] {
            let entry = entry(text, most, Part::Done);
            assert_eq!(entry.size.h, most as f64 * BODY.pitch);
            let [_, words] = halves(&entry, false);
            let full = WIDE - SIGN.w - GAP;
            let lines = words
                .chunks((BODY.pitch * 2.0) as usize)
                .map(|line| longest(line, Look::default().pale()));
            assert!(
                lines.clone().all(|line| line > 0.7 * full && line <= full),
                "{:?}",
                lines.collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn it_begins_where_one_begins_to_read() {
        let entry = entry("افتح الميزانية", 2, Part::ToCome);
        let [sign, words] = halves(&entry, true);
        assert!(sign.iter().flatten().any(|[.., covered]| *covered > 200));
        let last = words
            .iter()
            .filter_map(|row| row.iter().rposition(|[.., covered]| *covered > 0));
        let gap = words[0].len() - last.max().unwrap();
        assert!((14..=24).contains(&gap), "{gap} pixels from the sign");
    }
}
