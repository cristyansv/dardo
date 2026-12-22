//! Words that come letter by letter, with a light on the newest of them.

use std::time::{Duration, Instant};

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_core_foundation::CGPoint;
use objc2_quartz_core::{CAGradientLayer, CALayer};

use super::canvas::{Canvas, cut, locate, shade};
use super::looping::Loop;
use super::place::rect;
use super::words::{Style, Words};
use crate::breaking::{balanced, going_on};
use crate::bubble::{Bubble, Voice};
use crate::colour::Colour;
use crate::fitting::fitted;
use crate::flow::{Flow, reached};
use crate::geometry::Size;
use crate::layout::LINE;
use crate::lettering::Letters;
use crate::signs::signs;
use crate::theme::{Glow, WHITE};

/// No line is longer than that.
const WIDEST: f64 = 400.0;
/// Before a line and after it.
const SIDE: f64 = 18.0;
/// Of a long text only the last lines run by.
const RUN: usize = 12;
/// Letters come in over so much of a line behind the caret, and light is on so
/// much of it.
const SOFT: f64 = 20.0;
const LIT: f64 = 150.0;
/// So wide, and so much higher than the capitals at each end.
const CARET: f64 = 2.0;
const TALLER: f64 = 2.0;
/// Before the ink of a letter.
const AIR: f64 = 1.0;
/// Under the newest letter.
const SHINE: Size = Size::new(150.0, 84.0);

/// So many lines show of what runs by, and of what is said, to read it.
const PASSES: usize = 3;
const STAYS: usize = 7;
/// What is said at once in more lines than that is set smaller.
const SHORT: usize = 2;

/// How lines lie on the glass.
#[derive(Debug, Clone, Copy)]
struct Rows {
    letters: Letters,
    /// More of them do not show at once.
    most: usize,
}

pub(crate) struct Speech {
    /// It ends where the glass does.
    pub layer: Retained<CALayer>,
    style: Style,
    /// All of it, as it breaks.
    text: Vec<String>,
    canvas: Canvas,
    rows: Rows,
    /// Holds the lines, and goes up when there are more than show.
    page: Retained<CALayer>,
    lines: Vec<Line>,
    flow: Flow,
    caret: Retained<CALayer>,
    shine: Retained<CAGradientLayer>,
    /// More can come after the last letter.
    is_open: bool,
}

struct Line {
    layer: Retained<CALayer>,
    width: f64,
    is_from_right: bool,
    /// Its letters come in where this ends.
    wipe: Retained<CAGradientLayer>,
    /// The same letters, lit.
    lit: Retained<CALayer>,
    light: Retained<CAGradientLayer>,
}

impl Speech {
    /// `before`: what this one goes on from.
    pub fn new(canvas: Canvas, bubble: &Bubble, before: Option<&Speech>) -> Speech {
        let ink = canvas.look.ink();
        let shown = printed(bubble.voice, &bubble.text);
        let (style, text) = set(bubble.voice, &shown, before, ink);
        let rows = Rows {
            letters: style.letters(),
            most: if bubble.voice == Voice::Said { STAYS } else { PASSES },
        };
        let is_open = bubble.voice != Voice::Said;
        // What is heard or written flows: its last lines are the news.
        let (gone, all) = text.split_at(text.len().saturating_sub(RUN));
        let known: String = bubble.text.chars().take(bubble.known).collect();
        let known = printed(bubble.voice, &known).chars().count();
        let known = known.saturating_sub(gone.iter().map(|line| line.chars().count()).sum());
        let (on, letters) = reached(all.iter().map(String::as_str), known);
        let words = |(n, line): (usize, &String)| {
            // The next letter comes after the last space there is.
            let goes_on = is_open && n + 1 == all.len();
            let line = if goes_on {
                line.trim_end_matches(['\n', '\r'])
            } else {
                line.trim_end()
            };
            Words::new(line, style, ink)
        };
        let words: Vec<Words> = all.iter().enumerate().map(words).collect();
        let widths: Vec<f64> = words.iter().map(|line| line.typeset().width().min(WIDEST)).collect();
        // Letters stand closer together, or as one, in the line they are in.
        let before = |line: &String| line.chars().take(letters).map(char::len_utf16).sum();
        let along = all
            .get(on)
            .map_or(0.0, |line| words[on].typeset().along(before(line)).min(widths[on]));
        let from = widths[..on].iter().sum::<f64>() + along;

        let layer = canvas.group();
        let page = canvas.group();
        let shine = shine(canvas);
        page.addSublayer(&shine);
        let mut lines = Vec::new();
        for (words, width) in words.iter().zip(&widths) {
            let line = Line::new(canvas, words, *width);
            page.addSublayer(&line.layer);
            lines.push(line);
        }
        let caret = caret(canvas, rows.letters);
        page.addSublayer(&caret);
        if is_open {
            let waits = Loop {
                waits: Duration::from_millis(500),
                ..Loop::returning("opacity", 1.0, 0.2, Duration::from_millis(520))
            };
            waits.run(&caret, canvas);
        }
        layer.setMasksToBounds(true);
        layer.addSublayer(&page);
        Speech {
            layer,
            style,
            text,
            canvas,
            rows,
            page,
            lines,
            flow: Flow::new(widths, from),
            caret,
            shine,
            is_open,
        }
    }

    pub fn fit(&self, size: Size, round: f64) {
        self.layer.setFrame(rect(size.at(0.0, 0.0)));
        self.layer.setCornerRadius(round);
    }

    /// How much room it takes when so much of what is new has come.
    pub fn size(&self, come: f64) -> Size {
        let along = self.flow.along(come);
        let rows = self.flow.rows(along).min(self.rows.most as f64);
        let wide = self.flow.width(along).ceil() + 2.0 * SIDE;
        Size::new(wide.max(LINE), self.rows.height(rows))
    }

    /// On the glass that it was fitted to.
    pub fn show(&self, bubble: &Bubble, come: f64, now: Instant) {
        let light = bubble.light(now);
        let along = self.flow.along(come);
        let up = (self.flow.rows(along) - self.rows.most as f64).max(0.0);
        for (n, (line, x)) in self.lines.iter().zip(self.flow.on_lines(along)).enumerate() {
            line.show(x, light);
            line.go(up - n as f64);
            line.layer
                .setPosition(CGPoint::new(self.left(line), self.rows.at(n as f64)));
        }
        let (row, x) = self.flow.caret(along);
        let next = Point::new(
            self.lines.get(row).map_or(SIDE, |line| self.left(line) + line.next(x)),
            self.rows.at(row as f64),
        );
        let caret = caret_size(self.rows.letters);
        let from_right = self.lines.get(row).is_some_and(|line| line.is_from_right);
        let from = next.moved(
            if from_right { -AIR - CARET } else { AIR },
            (self.rows.letters.pitch - caret.h) / 2.0,
        );
        self.caret.setFrame(rect(self.canvas.sharp(caret.at(from.x, from.y))));
        self.caret.setHidden(!self.is_open && light == 0.0);
        self.shine
            .setFrame(rect(SHINE.around(next.moved(0.0, self.rows.letters.pitch / 2.0))));
        self.shine.setOpacity(light as f32);
        let gone = self.canvas.pixel(up * self.rows.letters.pitch);
        self.page.setPosition(CGPoint::new(0.0, -gone));
    }

    /// Where a line has its left end on the glass. One that is read from the
    /// right begins at the right side.
    fn left(&self, line: &Line) -> f64 {
        if line.is_from_right {
            let right = self.layer.bounds().size.width - SIDE;
            self.canvas.pixel(right - line.width)
        } else {
            SIDE
        }
    }
}

impl Rows {
    /// Of the glass, with so many of them.
    fn height(self, rows: f64) -> f64 {
        self.at(rows) + self.at(0.0)
    }

    /// Where one begins. The first is in the middle of the glass when it is
    /// alone.
    fn at(self, row: f64) -> f64 {
        ((LINE - self.letters.pitch) / 2.0).round() + row * self.letters.pitch
    }
}

impl Line {
    /// Its places are from its top left corner.
    fn new(canvas: Canvas, words: &Words, width: f64) -> Line {
        let Letters { points, pitch, .. } = words.letters;
        let is_from_right = words.typeset().is_from_right();
        let place = Rect::new(0.0, 0.0, width, pitch);
        // Some letters reach out of their line, and none of them is cut.
        let across = |wide: f64| Rect::new(0.0, -points, wide, pitch + 2.0 * points);
        let (from, to) = if is_from_right { (1.0, 0.0) } else { (0.0, 1.0) };
        let layer = canvas.group();
        layer.addSublayer(&canvas.line(words, place));
        let lit = canvas.group();
        let fresh = canvas.look.fresh();
        let colours = [fresh[0].faded(0.0), fresh[0], fresh[1], fresh[2], fresh[3]];
        let light = canvas.gradient(across(LIT), &colours, (from, 0.5), (to, 0.5));
        lit.addSublayer(&light);
        cut(&lit, &canvas.stencil(words, place));
        layer.addSublayer(&lit);
        let long = width + SOFT + points;
        let colours = [WHITE, WHITE, WHITE.faded(0.0)];
        let wipe = canvas.gradient(across(long), &colours, (from, 0.5), (to, 0.5));
        locate(&wipe, &[0.0, 1.0 - SOFT / long, 1.0]);
        Line {
            layer,
            width,
            is_from_right,
            wipe,
            lit,
            light,
        }
    }

    /// Where the next letter begins, so far from the first one.
    fn next(&self, along: f64) -> f64 {
        if self.is_from_right { self.width - along } else { along }
    }

    /// So much of its way up, out of the glass. It has faded before it gets
    /// there.
    fn go(&self, share: f64) {
        let left = 1.0 - share.clamp(0.0, 1.0);
        self.layer.setOpacity((left * left) as f32);
    }

    /// `x`: where the caret is, from its start.
    fn show(&self, x: f64, light: f64) {
        self.layer.setHidden(x <= 0.0);
        // When the caret has come to the end, the last letters still do.
        let end = x + SOFT * (4.0 * (1.0 - light)).min(1.0);
        if end >= self.width + SOFT {
            // SAFETY: a layer needs no mask.
            unsafe { self.layer.setMask(None) };
        } else {
            let middle = self.next(end - self.wipe.bounds().size.width / 2.0);
            self.wipe.setPosition(CGPoint::new(middle, self.wipe.position().y));
            cut(&self.layer, &self.wipe);
        }
        let is_lit = light > 0.0 && x - LIT < self.width;
        self.lit.setHidden(!is_lit);
        self.lit.setOpacity(light as f32);
        let middle = self.next(x + 6.0 - LIT / 2.0);
        self.light.setPosition(CGPoint::new(middle, self.light.position().y));
    }
}

/// What is written looks as it does in the app.
fn printed(voice: Voice, text: &str) -> String {
    match voice {
        Voice::Typed => text.to_owned(),
        Voice::Heard | Voice::Said => signs(text),
    }
}

/// In which style, and its lines. Words that go on from others stay as they
/// were set: nobody wants to look for the place where they are.
fn set(voice: Voice, text: &str, before: Option<&Speech>, ink: Colour) -> (Style, Vec<String>) {
    let lines = |style: Style| move |text: &str, room: f64| Words::new(text, style, ink).lines(room);
    let large = lines(Style::Large);
    if let Some(Speech {
        style, text: before, ..
    }) = before
    {
        let set = lines(*style);
        return (*style, going_on(before, text, |text| set(text, WIDEST)));
    }
    match voice {
        Voice::Heard => (Style::Large, going_on(&[], text, |text| large(text, WIDEST))),
        Voice::Said if large(text, WIDEST).len() > SHORT => {
            let small = lines(Style::Body);
            let text = fitted(text, |text| small(text, WIDEST).len() <= STAYS);
            (Style::Body, balanced(&text, WIDEST, small))
        }
        Voice::Said | Voice::Typed => (Style::Large, balanced(text, WIDEST, large)),
    }
}

fn caret_size(letters: Letters) -> Size {
    Size::new(CARET, letters.capitals().round() + 2.0 * TALLER)
}

fn caret(canvas: Canvas, letters: Letters) -> Retained<CALayer> {
    let [_, _, near, new] = canvas.look.fresh();
    let area = caret_size(letters).at(0.0, 0.0);
    let caret = canvas.gradient(area, &[new, near], (0.5, 0.0), (0.5, 1.0));
    caret.setCornerRadius(CARET / 2.0);
    shade(&caret, Glow::new(near, 5.0, 0.0));
    caret.into_super()
}

/// The light of the newest letter on the glass.
fn shine(canvas: Canvas) -> Retained<CAGradientLayer> {
    let [_, far, near, _] = canvas.look.fresh();
    canvas.radial(
        SHINE.at(0.0, 0.0),
        &[near.faded(0.34), near.faded(0.17), far.faded(0.05), far.faded(0.0)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Look;

    const FOUND: &str = "I found three budgets. The newest one is from Monday.";

    /// Each goes on from the one before, if it can.
    fn set(voice: Voice, texts: &[&str]) -> Vec<(Style, Vec<String>)> {
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: None,
        };
        let now = Instant::now();
        let mut last: Option<(Bubble, Speech)> = None;
        let sets = texts.iter().map(|text| {
            let bubble = Bubble::new(text, voice, last.as_ref().map(|(bubble, _)| bubble), now);
            let speech = Speech::new(canvas, &bubble, last.as_ref().map(|(_, speech)| speech));
            let set = (speech.style, speech.text.clone());
            last = Some((bubble, speech));
            set
        });
        sets.collect()
    }

    #[test]
    fn what_is_said_at_length_is_smaller_and_all_of_it_shows() {
        let long = format!("{FOUND} {FOUND} {FOUND}");
        let sets = [FOUND, &long, &long.repeat(9)].map(|text| set(Voice::Said, &[text]).remove(0));
        let looks = sets.each_ref().map(|(style, lines)| (*style, lines.len()));
        assert_eq!(looks, [(Style::Large, 2), (Style::Body, 3), (Style::Body, STAYS)]);
        assert_eq!(sets[1].1.concat(), long);
        assert!(sets[2].1.concat().ends_with('…'));
    }

    #[test]
    fn only_what_is_typed_keeps_the_signs_of_a_keyboard() {
        let text = "It's \"here\"...";
        for (voice, seen) in [
            (Voice::Said, "It’s “here”…"),
            (Voice::Heard, "It’s “here”…"),
            (Voice::Typed, text),
        ] {
            assert_eq!(set(voice, &[text])[0].1.concat(), seen);
        }
    }

    #[test]
    fn words_stay_where_they_are_while_more_of_them_come() {
        let more = [
            FOUND.to_owned(),
            format!("{FOUND} Shall I open it?"),
            format!("{FOUND} {FOUND}"),
        ];
        for voice in [Voice::Said, Voice::Heard] {
            let sets = set(voice, &more.each_ref().map(String::as_str));
            for ((style, lines), text) in sets.iter().zip(&more) {
                assert_eq!(
                    (*style, &lines[0], &lines.concat()),
                    (Style::Large, &sets[0].1[0], text)
                );
            }
        }
    }

    /// As it is when all of it has come.
    fn come(text: &str, voice: Voice) -> Speech {
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: Some(Duration::ZERO),
        };
        let start = Instant::now();
        let bubble = Bubble::new(text, voice, None, start);
        let speech = Speech::new(canvas, &bubble, None);
        speech.fit(speech.size(1.0), LINE / 2.0);
        speech.show(&bubble, 1.0, start + Duration::from_secs(9));
        speech
    }

    #[test]
    fn the_caret_stands_where_the_next_letter_will() {
        for text in ["Open", "Open the ", "office ✓", "Ñandú 🎯", ""] {
            let speech = come(text, Voice::Typed);
            let caret = speech.caret.frame();
            let width = Words::new(text, Style::Large, WHITE).typeset().width();
            assert!(
                (caret.min().x - SIDE - width - AIR).abs() <= 0.25,
                "{text}: {caret:?} {width}"
            );
            assert_eq!((caret.size.width, caret.size.height), (2.0, 16.0), "{text}");
            assert_eq!(caret.min().y + caret.size.height / 2.0, LINE / 2.0, "{text}");
        }
        let hebrew = come("שלום", Voice::Typed);
        let caret = hebrew.caret.frame().max().x;
        assert!((caret - (SIDE - AIR)).abs() < 1.0, "at its left end: {caret}");
    }

    #[test]
    fn what_is_read_from_the_right_is_seen_while_it_comes() {
        let start = Instant::now();
        let bubble = Bubble::new("مرحبا بالعالم", Voice::Typed, None, start);
        let speech = come(&bubble.text, Voice::Typed);
        let line = &speech.lines[0];
        for come in [0.4, 0.7, 1.0] {
            let size = speech.size(come);
            speech.fit(size, LINE / 2.0);
            speech.show(&bubble, come, start);
            let right = line.layer.position().x + line.width;
            assert!((right - (size.w - SIDE)).abs() < 1.0, "it begins at the right side");
            let caret = speech.caret.frame();
            assert!((caret.max().x - (SIDE - AIR)).abs() < 1.0, "{come}: {caret:?}");
        }
    }

    #[test]
    fn a_line_fades_on_its_way_out_and_those_that_stay_are_whole() {
        let start = Instant::now();
        let bubble = Bubble::new(&"and one more thing ".repeat(12), Voice::Typed, None, start);
        let speech = come(&bubble.text, Voice::Typed);
        let (all, most) = (speech.lines.len(), speech.rows.most);
        assert!(all > most + 1, "{all}");
        let seen = |come: f64| -> Vec<f32> {
            speech.show(&bubble, come, start);
            speech.lines.iter().map(|line| line.layer.opacity()).collect()
        };
        let mut ways = 0;
        for step in 0..=200 {
            let seen = seen(f64::from(step) / 200.0);
            let gone = seen.iter().take_while(|line| **line < 1.0).count();
            assert!(
                seen[..gone.saturating_sub(1)].iter().all(|line| *line == 0.0),
                "{seen:?}"
            );
            assert!(seen[gone..].iter().all(|line| *line == 1.0), "{seen:?}");
            ways += usize::from(gone > 0 && seen[gone - 1] > 0.0);
        }
        assert!(ways > 10, "they do not jump: {ways}");
        assert_eq!(seen(1.0).iter().filter(|line| **line > 0.0).count(), most);
    }
}
