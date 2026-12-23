//! A part of a list: a sign that says how far it is, its words, and the line
//! through them once it is done.

use std::iter::once;
use std::time::{Duration, Instant};

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::canvas::{Canvas, colour};
use super::figure::light;
use super::outline::Outline;
use super::parts::sign;
use super::place::{point, rect};
use super::words::{Style, Words};
use crate::answer::Run;
use crate::breaking::balanced;
use crate::colour::Colour;
use crate::geometry::{Size, side};
use crate::lettering::BODY;
use crate::life::{ease_out, share};
use crate::list::Part;
use crate::theme::{Look, WHITE};

pub(crate) const SIGN: Rect = Rect::new(0.0, (BODY.pitch - 16.0) / 2.0, 16.0, 16.0);
/// From there to the words.
const GAP: f64 = 10.0;
/// Where the words begin.
pub(crate) const WORDS: f64 = SIGN.w + GAP;
/// The line goes through the middle of the small letters, in shares of their
/// size over what they stand on.
const THROUGH: f64 = 0.28;
const THICK: f64 = 1.0;
/// How long the line takes to go through all of them. The next part lights up as
/// slowly, once most of the line is there.
const TURNS: Duration = Duration::from_millis(250);
const NEXT: Duration = Duration::from_millis(125);
/// So far some letters reach out of their line.
const REACH: f64 = 4.0;

pub(crate) struct Entry {
    pub layer: Retained<CALayer>,
    pub size: Size,
    canvas: Canvas,
    /// Its words, line by line, and how wide each is at most. They break as they
    /// do when they are the widest: none of them moves when it is their turn.
    lines: Vec<(String, f64)>,
    /// The sign is at the right, where the words begin.
    is_from_right: bool,
    /// So much of its sign is under a button.
    covered: f64,
    /// How far it is, and how much of the way to look like that is behind it.
    shown: Option<(Part, f64)>,
    /// How it looks now, and how it did before for as long as one sees that.
    faces: Vec<Face>,
}

/// How it looks when it is that far.
struct Face {
    part: Part,
    layer: Retained<CALayer>,
    sign: Retained<CALayer>,
    /// What runs through that.
    light: Option<Retained<CALayer>>,
    /// Its words, line by line, and where each is as if one read from the left.
    lines: Vec<(Retained<CALayer>, Rect)>,
}

impl Entry {
    /// `most`: so many lines. What does not fit there ends in dots.
    pub fn new(canvas: Canvas, text: &str, wide: f64, most: usize, is_from_right: bool) -> Entry {
        let room = wide - WORDS;
        let now = |text: &str| words(canvas, text, Part::Now);
        let mut lines = balanced(text, room, |text, room| now(text).lines(room));
        let rest = lines.split_off(lines.len().clamp(1, most) - 1).concat();
        lines.push(rest);
        let size = Size::new(wide, lines.len() as f64 * BODY.pitch);
        let layer = canvas.group();
        layer.setFrame(rect(size.at(0.0, 0.0)));
        let lines = lines.into_iter().map(|line| {
            let wide = now(&line).line(room).w.max(1.0);
            (line, wide)
        });
        Entry {
            layer,
            size,
            canvas,
            lines: lines.collect(),
            is_from_right,
            covered: 0.0,
            shown: None,
            faces: Vec::new(),
        }
    }

    /// As narrow as its words allow.
    pub fn narrowest(&self) -> f64 {
        let widest = self.lines.iter().map(|(_, wide)| *wide).fold(0.0, f64::max);
        WORDS + widest
    }

    /// Before one sees it. Its words break as they did.
    pub fn narrow(&mut self, wide: f64) {
        self.size.w = wide;
        self.layer.setFrame(rect(self.size.at(0.0, 0.0)));
    }

    /// So much of a button is in the place of its sign.
    pub fn cover(&mut self, share: f64) {
        if self.covered != share {
            self.covered = share;
            self.turn(self.shown.map_or(1.0, |(_, way)| way));
        }
    }

    /// How far it was when it was shown last.
    pub fn part(&self) -> Option<Part> {
        self.shown.map(|(part, _)| part)
    }

    /// `was`: how far it was before, and until when. Returns whether it looks
    /// different in a moment.
    pub fn show(&mut self, part: Part, was: Option<(Part, Instant)>, now: Instant) -> bool {
        let was = was.filter(|_| !self.canvas.look.is_still);
        let way = was.map_or(1.0, |(_, until)| {
            let waits = if part == Part::Done { Duration::ZERO } else { NEXT };
            share(until + waits, TURNS, now)
        });
        let turns = way < 1.0;
        if self.shown.replace((part, way)) == Some((part, way)) {
            return turns;
        }
        let before = was.filter(|_| turns).map(|(part, _)| part);
        let mut there = std::mem::take(&mut self.faces);
        for part in once(part).chain(before) {
            let same = there.iter().position(|face| face.part == part);
            let face = same.map_or_else(|| self.face(part), |place| there.swap_remove(place));
            self.faces.push(face);
        }
        for gone in there {
            gone.layer.removeFromSuperlayer();
        }
        self.turn(way);
        turns
    }

    /// Whether the agent acts now: then a light runs through the sign of what it
    /// is at.
    pub fn run(&mut self, runs: bool) {
        let (canvas, area) = (self.canvas, self.side(SIGN));
        let runs = runs && !canvas.look.is_still;
        let face = self.faces.iter_mut().find(|face| face.part == Part::Now);
        let Some(face) = face.filter(|face| face.light.is_some() != runs) else {
            return;
        };
        if let Some(light) = face.light.take() {
            light.removeFromSuperlayer();
        } else {
            let light = light(canvas, area);
            face.sign.addSublayer(&light);
            face.light = Some(light);
        }
    }

    /// What it is now comes from where one begins to read, line by line, and there
    /// goes what it was.
    fn turn(&self, way: f64) {
        let wide: f64 = self.lines.iter().map(|(_, wide)| wide).sum();
        let mut left = ease_out(way) * wide;
        for (n, (_, wide)) in self.lines.iter().enumerate() {
            let here = (left / wide).clamp(0.0, 1.0);
            left -= wide;
            for (face, (from, to)) in self.faces.iter().zip([(0.0, here), (here, 1.0)]) {
                let (line, area) = &face.lines[n];
                let area = area.grown(REACH);
                let seen = self.side(Rect {
                    x: area.x + from * area.w,
                    w: (to - from) * area.w,
                    ..area
                });
                line.setBounds(rect(seen));
                line.setPosition(point(seen.center()));
                line.setMasksToBounds(way < 1.0);
            }
        }
        // First the one goes, and then the other one comes.
        for (face, seen) in self.faces.iter().zip([2.0 * way - 1.0, 1.0 - 2.0 * way]) {
            face.sign.setOpacity((seen.max(0.0) * (1.0 - self.covered)) as f32);
        }
    }

    fn face(&self, part: Part) -> Face {
        let canvas = self.canvas;
        let layer = canvas.group();
        self.layer.addSublayer(&layer);
        let sign = self.sign(part);
        layer.addSublayer(&sign);
        let lines = self.lines.iter().enumerate().map(|(n, (text, wide))| {
            let words = words(canvas, text, part);
            let area = words.line(*wide).at(WORDS, n as f64 * BODY.pitch);
            let line = canvas.group();
            line.addSublayer(&canvas.line(&words, self.side(area)));
            if part == Part::Done {
                line.addSublayer(&self.through(self.side(area)));
            }
            layer.addSublayer(&line);
            (line, area)
        });
        Face {
            part,
            sign,
            light: None,
            lines: lines.collect(),
            layer,
        }
    }

    /// The same place, seen from where one begins to read.
    fn side(&self, area: Rect) -> Rect {
        side(area, self.size.w, self.is_from_right)
    }

    fn sign(&self, part: Part) -> Retained<CALayer> {
        let (canvas, ink, area) = (self.canvas, ink(self.canvas.look, part), self.side(SIGN));
        match part {
            Part::Done => {
                let at = |x: f64, y: f64| Point::new(area.x + x, area.y + y);
                let check = Outline::new()
                    .start(at(3.0, 8.5))
                    .line(at(6.5, 12.0))
                    .line(at(13.0, 4.5));
                canvas.stroke(check.path(), ink, 1.75).into_super()
            }
            Part::Title | Part::Now => sign(canvas, area, None),
            Part::ToCome | Part::Added => {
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
        bold: matches!(part, Part::Title | Part::Now),
        ..Run::default()
    };
    let ink = match part {
        Part::Done | Part::Added => ink(look, part),
        _ => look.answer(),
    };
    Words::marked(&[run], Style::Body, ink, look.stressed())
}

/// Of a sign that is no dart.
fn ink(look: Look, part: Part) -> Colour {
    match part {
        Part::Added => look.added(),
        _ => look.pale(),
    }
}

#[cfg(test)]
mod tests {
    use objc2_foundation::NSString;
    use objc2_quartz_core::CABasicAnimation;

    use super::*;
    use crate::paint::coloured;

    const WIDE: f64 = 300.0;

    fn canvas(is_still: bool) -> Canvas {
        Canvas {
            look: Look {
                is_still,
                ..Look::default()
            },
            scale: 2.0,
            still_at: Some(Duration::from_millis(900)),
        }
    }

    fn entry(text: &str, most: usize, part: Part) -> Entry {
        let mut entry = Entry::new(canvas(false), text, WIDE, most, is_from_right(text));
        assert!(!entry.show(part, None, Instant::now()), "nothing moves");
        entry
    }

    /// One that was at `was`, so long after that ended, and whether it moves.
    fn turned(canvas: Canvas, text: &str, was: Part, part: Part, ms: u64) -> (Entry, bool) {
        let mut entry = Entry::new(canvas, text, WIDE, 2, is_from_right(text));
        let until = Instant::now();
        entry.show(was, None, until);
        let turns = entry.show(part, Some((was, until)), until + Duration::from_millis(ms));
        (entry, turns)
    }

    fn picture(entry: &Entry) -> Vec<[u8; 4]> {
        coloured(&entry.layer, entry.size, 2.0).0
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
            (Part::Added, look.added(), 0.0),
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
        for (n, sign) in signs.iter().enumerate() {
            assert!(!signs[..n].contains(sign), "{n} looks like another");
        }
    }

    #[test]
    fn one_that_waits_has_a_ring_of_its_own_colour() {
        let inked = |part: Part, ink: Colour| {
            let [sign, _] = halves(&entry("Book the court", 2, part), false);
            longest(&sign, ink)
        };
        let look = Look::default();
        assert!(inked(Part::Added, look.added()) > 1.0 && inked(Part::ToCome, look.added()) == 0.0);
        assert!(inked(Part::ToCome, look.pale()) > 1.0 && inked(Part::Added, look.pale()) == 0.0);
    }

    #[test]
    fn it_can_be_as_narrow_as_its_words() {
        for (text, is_from_right) in [("Book the court", false), ("افتح الميزانية", true)] {
            let mut entry = Entry::new(canvas(false), text, WIDE, 2, is_from_right);
            let wide = entry.narrowest();
            assert!(wide > WORDS + 40.0 && wide < WIDE / 2.0, "{text}: {wide}");
            entry.narrow(wide);
            entry.show(Part::Now, None, Instant::now());
            assert_eq!((entry.size.w, entry.size.h), (wide, BODY.pitch));
            let [sign, words] = halves(&entry, is_from_right);
            let is_there = |rows: &[Vec<[u8; 4]>]| rows.iter().flatten().any(|[.., covered]| *covered > 200);
            assert!(is_there(&sign) && is_there(&words), "{text}: none of it is cut off");
        }
        let two = "Look for the mails that Ana has sent since Monday, and open the newest";
        let mut entry = Entry::new(canvas(false), two, WIDE, 2, false);
        let wide = entry.narrowest();
        entry.narrow(wide);
        assert!(wide <= WIDE && entry.size.h == 2.0 * BODY.pitch);
    }

    #[test]
    fn a_button_takes_the_place_of_its_sign() {
        let mut entry = entry("Book the court", 2, Part::Added);
        let [sign, words] = halves(&entry, false);
        entry.cover(1.0);
        let [covered, same] = halves(&entry, false);
        assert!(covered.iter().flatten().all(|[.., covered]| *covered == 0));
        assert!(same == words, "its words stay");
        // It is the turn of this one while the pointer is on it.
        entry.show(Part::Now, None, Instant::now());
        assert!(
            halves(&entry, false)[0]
                .iter()
                .flatten()
                .all(|[.., covered]| *covered == 0)
        );
        entry.cover(0.0);
        assert!(halves(&entry, false)[0] != sign, "it is a dart by now");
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

    /// From where to where there is a line through its words, in each line of
    /// them.
    fn lines(entry: &Entry) -> Vec<(f64, f64)> {
        let ink = Look::default().pale();
        let ink = [ink.b, ink.g, ink.r, 1.0].map(|part| (part * 255.0).round() as u8);
        let (pixels, wide) = coloured(&entry.layer, entry.size, 2.0);
        let sign = (SIGN.w * 2.0) as usize;
        let words = match entry.is_from_right {
            true => 0..wide - sign,
            false => sign..wide,
        };
        let lines = pixels.chunks(wide * (BODY.pitch * 2.0) as usize);
        let line = |line: &[[u8; 4]]| {
            let inked = |row: &[[u8; 4]]| -> Vec<usize> { words.clone().filter(|x| row[*x] == ink).collect() };
            let row = line.chunks(wide).map(inked).max_by_key(Vec::len).unwrap();
            let ends = row.first().zip(row.last());
            ends.map_or((0.0, 0.0), |(first, last)| {
                (*first as f64 / 2.0, (last + 1) as f64 / 2.0)
            })
        };
        lines.map(line).collect()
    }

    #[test]
    fn the_line_goes_through_it_from_where_one_begins_to_read() {
        let near = |this: f64, that: f64| (this - that).abs() <= 1.5;
        for (text, is_from_right) in [("Find the invoice", false), ("افتح الميزانية", true)] {
            let wide = Words::new(text, Style::Body, WHITE).typeset().width();
            let longs = [40, 80, 250].map(|ms| {
                let (entry, turns) = turned(canvas(false), text, Part::Now, Part::Done, ms);
                assert_eq!(turns, ms < 250);
                let (from, to) = lines(&entry)[0];
                let begins = if is_from_right { WIDE - to } else { from };
                assert!(near(begins, SIGN.w + GAP), "{text}: {begins} after {ms} ms");
                to - from
            });
            let [first, second, last] = longs.map(|long| long / wide);
            assert!(
                first > 0.3 && first + 0.2 < second && second < 0.95,
                "{text}: {longs:?}"
            );
            assert!(near(longs[2], wide), "{text}: {last}");
        }
        let two = "Look for the mails that Ana has sent since Monday, and open the newest";
        let long = |ms: u64| {
            let (entry, _) = turned(canvas(false), two, Part::Now, Part::Done, ms);
            let lines = lines(&entry);
            [lines[0], lines[1]].map(|(from, to)| to - from)
        };
        let (half, all) = (long(70), long(250));
        assert!(near(half[0], all[0]) && half[1] < 0.3 * all[1], "{half:?} of {all:?}");
    }

    #[test]
    fn one_without_words_is_only_a_sign() {
        let (entry, turns) = turned(canvas(false), "", Part::Now, Part::Done, 200);
        assert!(turns && entry.size.h == BODY.pitch);
        assert!(picture(&entry).iter().any(|[.., covered]| *covered > 0));
    }

    #[test]
    fn nothing_is_left_of_what_it_was() {
        let text = "Find the invoice";
        for (was, part, ms) in [
            (Part::Now, Part::Done, 250),
            (Part::ToCome, Part::Now, 375),
            (Part::Done, Part::Now, 375),
        ] {
            let (seen, turns) = turned(canvas(false), text, was, part, ms);
            assert!(!turns && picture(&seen) == picture(&entry(text, 2, part)), "{part:?}");
        }
    }

    #[test]
    fn the_next_one_waits_for_most_of_the_line() {
        let text = "Copy the total";
        let at = |ms: u64| turned(canvas(false), text, Part::ToCome, Part::Now, ms);
        let [to_come, now] = [Part::ToCome, Part::Now].map(|part| picture(&entry(text, 2, part)));
        let (waits, turns) = at(125);
        assert!(turns && picture(&waits) == to_come);
        let half = picture(&at(250).0);
        assert!(half != to_come && half != now);
    }

    #[test]
    fn who_wants_no_motion_sees_none() {
        let text = "Find the invoice";
        let (mut seen, turns) = turned(canvas(true), text, Part::Now, Part::Done, 0);
        assert!(!turns && picture(&seen) == picture(&entry(text, 2, Part::Done)));
        seen.show(Part::Now, None, Instant::now());
        seen.run(true);
        assert!(picture(&seen) == picture(&entry(text, 2, Part::Now)));
    }

    #[test]
    fn a_light_runs_through_the_sign_of_what_it_is_at() {
        let text = "Find the invoice";
        for (part, is_seen) in [(Part::Done, false), (Part::Now, true), (Part::ToCome, false)] {
            let mut entry = entry(text, 2, part);
            let still = picture(&entry);
            entry.run(true);
            let lit = picture(&entry);
            assert_eq!(lit != still, is_seen, "{part:?}");
            let mut beyond = lit.iter().zip(&still).filter(|(_, still)| still[3] == 0);
            assert!(beyond.all(|(lit, _)| lit[3] == 0), "it stays inside of the sign");
            entry.run(false);
            assert!(picture(&entry) == still, "the agent rests");
        }

        let moving = Canvas {
            still_at: None,
            ..canvas(false)
        };
        let (mut entry, _) = turned(moving, text, Part::ToCome, Part::Now, 375);
        entry.run(true);
        let light = entry.faces[0].light.clone().unwrap();
        // SAFETY: nobody changes them meanwhile.
        let run = unsafe {
            let along = light.sublayers().unwrap().objectAtIndex(0);
            let beam = along.sublayers().unwrap().objectAtIndex(0);
            beam.animationForKey(&NSString::from_str("transform.translation.x"))
        };
        let run = run.unwrap().downcast::<CABasicAnimation>().unwrap();
        assert_eq!(run.preferredFrameRateRange().maximum, 30.0);
    }
}
