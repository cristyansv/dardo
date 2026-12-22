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
const CARET: Size = Size::new(2.5, 19.0);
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
    /// From one to the next.
    pitch: f64,
    /// More of them do not show at once.
    most: usize,
}

pub(crate) struct Speech {
    /// It ends where the glass does.
    pub layer: Retained<CALayer>,
    style: Style,
    /// All of it, as it breaks.
    text: Vec<String>,
    rows: Rows,
    /// Holds the lines, and goes up when there are more than show.
    page: Retained<CALayer>,
    /// The ones that go fade at the top.
    fading: Option<Retained<CAGradientLayer>>,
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
            pitch: style.letters().pitch,
            most: if bubble.voice == Voice::Said { STAYS } else { PASSES },
        };
        let words = |text: &str| Words::new(text, style, ink);
        // What is heard or written flows: its last lines are the news.
        let (gone, all) = text.split_at(text.len().saturating_sub(RUN));
        let known: String = bubble.text.chars().take(bubble.known).collect();
        let known = printed(bubble.voice, &known).chars().count();
        let known = known.saturating_sub(gone.iter().map(|line| line.chars().count()).sum());
        let (on, letters) = reached(all.iter().map(String::as_str), known);
        let widths: Vec<f64> = all.iter().map(|line| words(line.trim_end()).line(WIDEST).w).collect();
        let before: String = all.get(on).map_or("", String::as_str).chars().take(letters).collect();
        let from =
            widths[..on].iter().sum::<f64>() + words(&before).line(WIDEST).w.min(*widths.get(on).unwrap_or(&0.0));

        let layer = canvas.group();
        let page = canvas.group();
        let shine = shine(canvas);
        page.addSublayer(&shine);
        let mut lines = Vec::new();
        for (n, (text, width)) in all.iter().zip(&widths).enumerate() {
            let line = Line::new(canvas, &words(text.trim_end()), *width, rows.pitch);
            let top = rows.top() + n as f64 * rows.pitch;
            line.layer
                .setFrame(rect(Rect::new(SIDE, top, width + SOFT, rows.pitch)));
            page.addSublayer(&line.layer);
            lines.push(line);
        }
        let caret = caret(canvas);
        page.addSublayer(&caret);
        let is_open = bubble.voice != Voice::Said;
        if is_open {
            let waits = Loop {
                waits: Duration::from_millis(500),
                ..Loop::returning("opacity", 1.0, 0.2, Duration::from_millis(520))
            };
            waits.run(&caret, canvas);
        }
        let shows = Size::new(WIDEST + 2.0 * SIDE, rows.height(rows.most as f64)).at(0.0, 0.0);
        let window = canvas.group();
        window.setFrame(rect(shows));
        window.addSublayer(&page);
        let fading = (lines.len() > rows.most).then(|| fading(canvas, shows));
        if let Some(fading) = &fading {
            cut(&window, fading);
        }
        layer.setMasksToBounds(true);
        layer.addSublayer(&window);
        Speech {
            layer,
            style,
            text,
            rows,
            page,
            fading,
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
        Size::new((self.flow.width(along) + 2.0 * SIDE).max(LINE), self.rows.height(rows))
    }

    pub fn show(&self, bubble: &Bubble, come: f64, now: Instant) {
        let light = bubble.light(now);
        let along = self.flow.along(come);
        for (line, x) in self.lines.iter().zip(self.flow.on_lines(along)) {
            line.show(x, light);
        }
        let (row, x) = self.flow.caret(along);
        let middle = Point::new(SIDE + x + 2.0, self.rows.top() + (row as f64 + 0.5) * self.rows.pitch);
        self.caret.setFrame(rect(CARET.around(middle)));
        self.caret.setHidden(!self.is_open && light == 0.0);
        self.shine.setFrame(rect(SHINE.around(middle)));
        self.shine.setOpacity(light as f32);
        let up = (self.flow.rows(along) - self.rows.most as f64).max(0.0);
        self.page.setPosition(CGPoint::new(0.0, -up * self.rows.pitch));
        if let Some(fading) = &self.fading {
            fade_at_top(fading, up.min(1.0));
        }
    }
}

impl Rows {
    /// Of the glass, with so many of them.
    fn height(self, rows: f64) -> f64 {
        2.0 * self.top() + rows * self.pitch
    }

    /// Over the first one. Alone it is as high in every size.
    fn top(self) -> f64 {
        (LINE - self.pitch) / 2.0
    }
}

impl Line {
    fn new(canvas: Canvas, words: &Words, width: f64, pitch: f64) -> Line {
        let high = words.line(WIDEST).h;
        let place = Rect::new(0.0, (pitch - high) / 2.0, width, high);
        let layer = canvas.group();
        layer.addSublayer(&canvas.line(words, place));
        let lit = canvas.group();
        lit.setFrame(rect(Rect::new(0.0, 0.0, width + SOFT, pitch)));
        let fresh = canvas.look.fresh();
        let colours = [fresh[0].faded(0.0), fresh[0], fresh[1], fresh[2], fresh[3]];
        let light = canvas.gradient(Rect::new(0.0, 0.0, LIT, pitch), &colours, (0.0, 0.5), (1.0, 0.5));
        lit.addSublayer(&light);
        cut(&lit, &canvas.line(words, place));
        layer.addSublayer(&lit);
        let long = width + SOFT;
        let wipe = canvas.gradient(
            Rect::new(0.0, 0.0, long, pitch),
            &[WHITE, WHITE, WHITE.faded(0.0)],
            (0.0, 0.5),
            (1.0, 0.5),
        );
        locate(&wipe, &[0.0, 1.0 - SOFT / long, 1.0]);
        Line {
            layer,
            width,
            wipe,
            lit,
            light,
        }
    }

    /// `x`: where the caret is, from its start.
    fn show(&self, x: f64, light: f64) {
        self.layer.setHidden(x <= 0.0);
        // When the caret has come to the end, the last letters still do.
        let end = x + SOFT * (4.0 * (1.0 - light)).min(1.0);
        let long = self.width + SOFT;
        if end >= long {
            // SAFETY: a layer needs no mask.
            unsafe { self.layer.setMask(None) };
        } else {
            self.wipe
                .setPosition(CGPoint::new(end - long / 2.0, self.wipe.position().y));
            cut(&self.layer, &self.wipe);
        }
        let is_lit = light > 0.0 && x - LIT < self.width;
        self.lit.setHidden(!is_lit);
        self.lit.setOpacity(light as f32);
        self.light
            .setPosition(CGPoint::new(x + 6.0 - LIT / 2.0, self.light.position().y));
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

fn caret(canvas: Canvas) -> Retained<CALayer> {
    let [_, _, near, new] = canvas.look.fresh();
    let caret = canvas.gradient(CARET.at(0.0, 0.0), &[new, near], (0.5, 0.0), (0.5, 1.0));
    caret.setCornerRadius(CARET.w / 2.0);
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

fn fading(canvas: Canvas, area: Rect) -> Retained<CAGradientLayer> {
    let clear = WHITE.faded(0.0);
    canvas.gradient(area, &[clear, clear, WHITE, WHITE], (0.5, 0.0), (0.5, 1.0))
}

/// Nothing shows over the first of the lines that stay. `up`: how far the one
/// before has gone, from 0 to 1.
fn fade_at_top(fading: &CAGradientLayer, up: f64) {
    let high = fading.bounds().size.height;
    locate(fading, &[0.0, up * 10.5 / high, (up * 15.0 / high).max(0.001), 1.0]);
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
}
