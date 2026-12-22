//! What is said by the companion. The agent's words come letter by letter,
//! with a light on the newest of them, and the user's in plain ink.

mod line;

use std::time::{Duration, Instant};

use freefall_system::Point;
use objc2::rc::Retained;
use objc2_core_foundation::CGPoint;
use objc2_quartz_core::{CAGradientLayer, CALayer};

use self::line::{Line, Seen};
use super::canvas::{Canvas, shade};
use super::looping::Loop;
use super::place::rect;
use super::words::{Style, Words};
use crate::breaking::{balanced, going_on};
use crate::bubble::{Bubble, Voice};
use crate::colour::Colour;
use crate::fitting::fitted;
use crate::flow::{Flow, reached};
use crate::geometry::Size;
use crate::layout::{LINE, SIDE, WIDEST};
use crate::lettering::Letters;
use crate::signs::signs;
use crate::theme::{Glow, Look};

/// Of a long text only the last lines run by.
const RUN: usize = 12;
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
    /// `None`: the words are the user's.
    newest: Option<Newest>,
}

/// What is by the newest of the agent's letters.
struct Newest {
    caret: Retained<CALayer>,
    shine: Retained<CAGradientLayer>,
    /// The caret waits there for more.
    is_open: bool,
}

impl Speech {
    /// `before`: what this one goes on from.
    pub fn new(canvas: Canvas, bubble: &Bubble, before: Option<&Speech>) -> Speech {
        let ink = ink(bubble.voice, canvas.look);
        let shown = printed(bubble.voice, &bubble.text);
        let (style, text) = set(bubble.voice, &shown, before, ink);
        let rows = Rows {
            letters: style.letters(),
            most: if bubble.is_to_read() { STAYS } else { PASSES },
        };
        let is_open = bubble.voice == Voice::Typed;
        let is_lit = bubble.voice != Voice::Heard;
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
            let words = Words::new(line, style, ink);
            if bubble.voice == Voice::Hints {
                words.quote(canvas.look.ink());
            }
            words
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
        let newest = is_lit.then(|| Newest::new(canvas, rows.letters, is_open));
        if let Some(newest) = &newest {
            page.addSublayer(&newest.shine);
        }
        let mut lines = Vec::new();
        for (words, width) in words.iter().zip(&widths) {
            let line = Line::new(canvas, words, *width, is_lit);
            page.addSublayer(&line.layer);
            lines.push(line);
        }
        if let Some(newest) = &newest {
            page.addSublayer(&newest.caret);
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
            newest,
        }
    }

    pub fn fit(&self, size: Size, round: f64) {
        self.layer.setFrame(rect(size.at(0.0, 0.0)));
        self.layer.setCornerRadius(round);
    }

    /// How much room it takes when so much of what is new has come. What fades
    /// in takes all of it at once.
    pub fn size(&self, come: f64) -> Size {
        let along = self.flow.along(if self.newest.is_some() { come } else { 1.0 });
        let rows = self.flow.rows(along).min(self.rows.most as f64);
        let wide = self.flow.width(along).ceil() + 2.0 * SIDE;
        Size::new(wide.max(LINE), self.rows.height(rows))
    }

    /// On the glass that it was fitted to.
    pub fn show(&self, bubble: &Bubble, come: f64, now: Instant) {
        let light = bubble.light(now);
        let along = self.flow.along(come);
        let up = (self.flow.rows(along) - self.rows.most as f64).max(0.0);
        let ways = self.flow.on_lines(self.flow.along(0.0)).zip(self.flow.on_lines(along));
        for (n, (line, (from, to))) in self.lines.iter().zip(ways).enumerate() {
            line.show(Seen { from, to, come, light });
            line.go(up - n as f64);
            line.layer
                .setPosition(CGPoint::new(self.left(line), self.rows.at(n as f64)));
        }
        if let Some(newest) = &self.newest {
            let (row, x) = self.flow.caret(along);
            let line = self.lines.get(row);
            let next = Point::new(
                line.map_or(SIDE, |line| self.left(line) + line.next(x)),
                self.rows.at(row as f64),
            );
            let is_from_right = line.is_some_and(|line| line.is_from_right);
            newest.show(self.canvas, self.rows.letters, next, is_from_right, light);
        }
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

impl Newest {
    fn new(canvas: Canvas, letters: Letters, is_open: bool) -> Newest {
        let caret = caret(canvas, letters);
        if is_open {
            let waits = Loop {
                waits: Duration::from_millis(500),
                ..Loop::returning("opacity", 1.0, 0.2, Duration::from_millis(520))
            };
            waits.run(&caret, canvas);
        }
        Newest {
            caret,
            shine: shine(canvas),
            is_open,
        }
    }

    /// `next`: the top of the line where the next letter begins.
    fn show(&self, canvas: Canvas, letters: Letters, next: Point, is_from_right: bool, light: f64) {
        let caret = caret_size(letters);
        let from = next.moved(
            if is_from_right { -AIR - CARET } else { AIR },
            (letters.pitch - caret.h) / 2.0,
        );
        self.caret.setFrame(rect(canvas.sharp(caret.at(from.x, from.y))));
        self.caret.setHidden(!self.is_open && light == 0.0);
        self.shine
            .setFrame(rect(SHINE.around(next.moved(0.0, letters.pitch / 2.0))));
        self.shine.setOpacity(light as f32);
    }
}

/// Of an answer in a colour of its own: one sees at a glance who says it.
fn ink(voice: Voice, look: Look) -> Colour {
    match voice {
        Voice::Said | Voice::Hints => look.answer(),
        Voice::Heard | Voice::Warns | Voice::Typed => look.ink(),
    }
}

/// What is written looks as it does in the app.
fn printed(voice: Voice, text: &str) -> String {
    match voice {
        Voice::Typed => text.to_owned(),
        Voice::Heard | Voice::Said | Voice::Warns | Voice::Hints => signs(text),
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
        Voice::Said | Voice::Warns if large(text, WIDEST).len() > SHORT => {
            let small = lines(Style::Body);
            let text = fitted(text, |text| small(text, WIDEST).len() <= STAYS);
            (Style::Body, balanced(&text, WIDEST, small))
        }
        Voice::Said | Voice::Warns | Voice::Typed | Voice::Hints => (Style::Large, balanced(text, WIDEST, large)),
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
    use objc2_core_foundation::CGRect;

    use super::*;
    use crate::paint::{coloured, covered};
    use crate::theme::WHITE;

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

    fn caret_of(speech: &Speech) -> CGRect {
        speech.newest.as_ref().unwrap().caret.frame()
    }

    #[test]
    fn one_sees_at_a_glance_who_says_it() {
        for is_dark in [false, true] {
            let look = Look {
                is_dark,
                ..Look::default()
            };
            for voice in [Voice::Said, Voice::Hints] {
                assert_eq!(ink(voice, look), look.answer(), "{voice:?}");
            }
            for voice in [Voice::Heard, Voice::Warns, Voice::Typed] {
                assert_eq!(ink(voice, look), look.ink(), "{voice:?}");
            }
        }
        let is_lit = [Voice::Heard, Voice::Said, Voice::Warns, Voice::Typed]
            .map(|voice| come("Open the budget", voice).newest.is_some());
        assert_eq!(is_lit, [false, true, true, true]);
    }

    #[test]
    fn what_they_can_say_has_the_ink_of_what_they_say() {
        let text = "Say “open Notes”";
        let quote = Words::new(text, Style::Large, WHITE).typeset().along("Say ".len());
        // What is left of the quote, and the rest.
        let parts = |voice: Voice| {
            let speech = come(text, voice);
            let (pixels, wide) = coloured(&speech.layer, speech.size(1.0), 2.0);
            let quote = ((SIDE + quote) * 2.0) as usize;
            [0..quote, quote..wide].map(|part| {
                let rows = pixels.chunks(wide).flat_map(|row| &row[part.clone()]);
                rows.copied().collect::<Vec<_>>()
            })
        };
        let [[say, words], said, heard] = [Voice::Hints, Voice::Said, Voice::Heard].map(parts);
        assert!(say == said[0] && say != heard[0], "the agent tells them to");
        assert!(words == heard[1] && words != said[1], "and this is for them");
    }

    /// How much ink there is of the letters that were there before, and of the
    /// new ones, when so much of those has come.
    fn inks(speech: &Speech, bubble: &Bubble, come: f64) -> [u64; 2] {
        speech.fit(speech.size(1.0), LINE / 2.0);
        speech.show(bubble, come, bubble.since);
        let (ink, wide) = covered(&speech.layer, speech.size(1.0), 2.0);
        speech.layer.removeFromSuperlayer();
        let new = ((SIDE + speech.flow.along(0.0)) * 2.0) as usize;
        [0..new, new..wide].map(|part| {
            let rows = ink.chunks(wide).flat_map(|row| &row[part.clone()]);
            rows.map(|ink| u64::from(*ink)).sum()
        })
    }

    #[test]
    fn what_the_user_says_only_fades_in_and_the_rest_stays() {
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: Some(Duration::ZERO),
        };
        let start = Instant::now();
        let first = Bubble::new("Open the budget", Voice::Heard, None, start);
        let before = Speech::new(canvas, &first, None);
        let [none, all] = [0.0, 1.0].map(|come| inks(&before, &first, come));
        assert!(none == [0, 0] && all[1] > 0, "{none:?} {all:?}");
        let later = start + Duration::from_secs(1);
        let more = Bubble::new("Open the budget and send it now", Voice::Heard, Some(&first), later);
        let speech = Speech::new(canvas, &more, Some(&before));
        let [none, some, all] = [0.0, 0.5, 1.0].map(|come| inks(&speech, &more, come));
        assert!(
            none[0] > 0 && none[0] == some[0] && some[0] == all[0],
            "{none:?} {some:?} {all:?}"
        );
        assert_eq!(none[1], 0, "its new words are not there yet");
        let share = some[1] as f64 / all[1] as f64;
        assert!((share - 0.25).abs() < 0.03, "all of them come together: {share}");
        assert_eq!(
            speech.size(0.0),
            speech.size(1.0),
            "the glass is as large as it will be"
        );
    }

    #[test]
    fn the_caret_stands_where_the_next_letter_will() {
        for text in ["Open", "Open the ", "office ✓", "Ñandú 🎯", ""] {
            let speech = come(text, Voice::Typed);
            let caret = caret_of(&speech);
            let width = Words::new(text, Style::Large, WHITE).typeset().width();
            assert!(
                (caret.min().x - SIDE - width - AIR).abs() <= 0.25,
                "{text}: {caret:?} {width}"
            );
            assert_eq!((caret.size.width, caret.size.height), (2.0, 16.0), "{text}");
            assert_eq!(caret.min().y + caret.size.height / 2.0, LINE / 2.0, "{text}");
        }
        let hebrew = come("שלום", Voice::Typed);
        let caret = caret_of(&hebrew).max().x;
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
            let caret = caret_of(&speech);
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
