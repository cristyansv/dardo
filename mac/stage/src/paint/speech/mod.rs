//! What is said by the companion. The agent's words come letter by letter,
//! with a light on the newest of them, and the user's in plain ink.

mod line;

use std::ops::Range;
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
use crate::answer::Run;
use crate::breaking::{balanced, going_on};
use crate::bubble::{Bubble, Named, Stressed, Voice};
use crate::colour::Colour;
use crate::fitting::fitted;
use crate::flow::{Flow, reached};
use crate::geometry::Size;
use crate::keys::{Keys, SMALL};
use crate::layout::{LINE, SIDE, WIDEST};
use crate::lettering::Letters;
use crate::signs::signs;
use crate::stress::{are_few, weigh};
use crate::theme::{Glow, Look};
use crate::underline::Underline;

/// Of a long text only the last lines run by.
const RUN: usize = 12;
/// The letter that keys are in a printed text: what Unicode has for things
/// that are none.
const KEYS: char = '\u{FFFC}';
/// It stays with the key before it.
const TWICE: &str = "\u{A0}×2";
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
    /// What is free over the first one. It is in the middle of the glass when
    /// it is alone.
    above: f64,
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
        let shown = printed(bubble, usize::MAX);
        // Some signs of a printed text are one where a keyboard has three.
        let at = |letters: usize| printed(bubble, letters).chars().count();
        let keys = bubble.named.as_ref().map(|named| &named.keys);
        let looks = Looks {
            ink: ink(bubble.voice, canvas.look),
            stressed: canvas.look.stressed(),
            parts: (bubble.stressed.iter())
                .map(|part| at(part.letters.start)..at(part.letters.end))
                .collect(),
            keys: keys.map(|keys| SMALL.width(keys)),
        };
        // Without motion it is there from the first moment.
        let there = |part: &Stressed| (!canvas.look.is_still).then_some(part.there);
        let there: Vec<_> = bubble.stressed.iter().map(there).collect();
        let (style, text) = set(bubble.voice, &shown, before, &looks);
        let letters = style.letters();
        let rows = Rows {
            // Each of them begins where it is sharp.
            letters: Letters {
                pitch: canvas.pixel(letters.pitch),
                ..letters
            },
            above: canvas.pixel(((LINE - letters.pitch) / 2.0).round()),
            most: if bubble.is_to_read() { STAYS } else { PASSES },
        };
        let is_open = bubble.voice == Voice::Typed;
        let is_lit = bubble.voice != Voice::Heard;
        // What is heard or written flows: its last lines are the news.
        let (gone, all) = text.split_at(text.len().saturating_sub(RUN));
        let mut from: usize = gone.iter().map(|line| line.chars().count()).sum();
        let (on, letters) = reached(all.iter().map(String::as_str), at(bubble.known).saturating_sub(from));
        let words = |(n, line): (usize, &String)| {
            let start = from;
            from += line.chars().count();
            // The next letter comes after the last space there is.
            let goes_on = is_open && n + 1 == all.len();
            let line = if goes_on {
                line.trim_end_matches(['\n', '\r'])
            } else {
                line.trim_end()
            };
            let words = looks.words(line, start, style);
            if bubble.voice == Voice::Hints {
                words.quote(canvas.look.ink());
            }
            let under = looks.under(line, start, &words).into_iter();
            let under: Vec<_> = under.map(|(part, line)| (line, there[part])).collect();
            (words, under)
        };
        let (words, under): (Vec<_>, Vec<_>) = all.iter().enumerate().map(words).unzip();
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
        for ((words, under), width) in words.iter().zip(under).zip(&widths) {
            let keys = keys.and_then(|keys| Some((keys, words.room(KEYS)?)));
            let line = Line::new(canvas, words, *width, is_lit, under, keys);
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
            line.show(Seen { from, to, come, light }, now);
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
        let left = if line.is_from_right {
            self.layer.bounds().size.width - SIDE - line.width
        } else {
            SIDE
        };
        self.canvas.pixel(left)
    }
}

impl Rows {
    /// Of the glass, with so many of them.
    fn height(self, rows: f64) -> f64 {
        self.at(rows) + self.at(0.0)
    }

    /// Where one begins.
    fn at(self, row: f64) -> f64 {
        self.above + row * self.letters.pitch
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

/// How the letters of a text look.
struct Looks {
    ink: Colour,
    /// What stands out has this one, and where it is.
    stressed: Colour,
    parts: Vec<Range<usize>>,
    /// How wide the keys in it are.
    keys: Option<f64>,
}

impl Looks {
    /// Of a piece of the text. So many of its letters are before that.
    fn words(&self, text: &str, before: usize, style: Style) -> Words {
        let all = Run {
            text: text.to_owned(),
            ..Run::default()
        };
        let words = Words::marked(&weigh(&[all], before, &self.parts), style, self.ink, self.stressed);
        if let Some(width) = self.keys {
            words.make_room(KEYS, width);
        }
        words
    }

    /// Where a line belongs under the same piece, and under which part.
    fn under(&self, text: &str, before: usize, words: &Words) -> Vec<(usize, Underline)> {
        let units = |letters: usize| text.chars().take(letters).map(char::len_utf16).sum::<usize>();
        let (letters, line) = (words.letters, words.typeset());
        let under = |(n, part): (usize, &Range<usize>)| {
            let [from, to] = [part.start, part.end].map(|at| units(at.saturating_sub(before)));
            let part = line.span(from..to)?;
            let part = part.start..part.end.min(WIDEST);
            Some((
                n,
                Underline::new(part, letters.base(), letters.capitals(), line.is_from_right()),
            ))
        };
        let parts = self.parts.iter().enumerate();
        parts.filter(|(_, part)| are_few(part)).filter_map(under).collect()
    }
}

/// Of an answer in a colour of its own: one sees at a glance who says it.
fn ink(voice: Voice, look: Look) -> Colour {
    match voice {
        Voice::Said | Voice::Hints => look.answer(),
        Voice::Heard | Voice::Warns | Voice::Typed => look.ink(),
    }
}

/// Up to one of its letters. What is written looks as it does in the app.
/// Nobody sees where a model says that there is code. Keys are there once all of
/// what they are called is.
fn printed(bubble: &Bubble, letters: usize) -> String {
    let part = |letters: Range<usize>| {
        let part: String = (bubble.text.chars().skip(letters.start).take(letters.len())).collect();
        match bubble.voice {
            Voice::Typed => part,
            Voice::Heard | Voice::Said | Voice::Warns | Voice::Hints => signs(&part).replace('`', ""),
        }
    };
    let Some(Named { letters: called, keys }) = &bubble.named else {
        return part(0..letters);
    };
    let mut text = part(0..letters.min(called.start));
    if letters >= called.end {
        text.push(KEYS);
        if matches!(keys, Keys::Twice(_)) {
            text.push_str(TWICE);
        }
        text += &part(called.end..letters);
    }
    text
}

/// In which style, and its lines. Words that go on from others stay as they
/// were set: nobody wants to look for the place where they are.
fn set(voice: Voice, text: &str, before: Option<&Speech>, looks: &Looks) -> (Style, Vec<String>) {
    // It is always the rest of a text that breaks into lines.
    let lines = |all: &str, style: Style| {
        let all = all.chars().count();
        move |rest: &str, room: f64| {
            let before = all - rest.chars().count();
            looks.words(rest, before, style).lines(room)
        }
    };
    let large = lines(text, Style::Large);
    if let Some(Speech {
        style, text: before, ..
    }) = before
    {
        let set = lines(text, *style);
        return (*style, going_on(before, text, |text| set(text, WIDEST)));
    }
    match voice {
        Voice::Heard => (Style::Large, going_on(&[], text, |text| large(text, WIDEST))),
        Voice::Said | Voice::Warns if large(text, WIDEST).len() > SHORT => {
            let fits = |start: &str| looks.words(start, 0, Style::Body).lines(WIDEST).len() <= STAYS;
            let text = fitted(text, fits);
            (Style::Body, balanced(&text, WIDEST, lines(&text, Style::Body)))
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
    use crate::keys::Cap;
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
        let text = "It's \"here\"... `a\"b`";
        for (voice, seen) in [
            (Voice::Said, "It’s “here”… a\"b"),
            (Voice::Heard, "It’s “here”… a\"b"),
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

    /// Where its letters have that ink: from the left to the right, and from
    /// the top down.
    fn inked(speech: &Speech, ink: Colour) -> [f64; 4] {
        let (pixels, wide) = coloured(&speech.layer, speech.size(1.0), 2.0);
        speech.layer.removeFromSuperlayer();
        let ink = [ink.b, ink.g, ink.r, 1.0].map(|part| (part * 255.0).round() as u8);
        let places = pixels.iter().enumerate().filter(|(_, pixel)| **pixel == ink);
        places.fold([f64::MAX, 0.0, f64::MAX, 0.0], |[left, right, top, bottom], (n, _)| {
            let [x, y] = [n % wide, n / wide].map(|place| place as f64 / 2.0);
            [left.min(x), right.max(x), top.min(y), bottom.max(y)]
        })
    }

    #[test]
    fn what_an_answer_is_about_is_heavier_and_has_an_ink_of_its_own() {
        let look = Look::default();
        let wide = |text: &str, style: Style| Words::new(text, style, WHITE).typeset().width();
        for (text, before, word, after) in [
            ("It is at **four**, with Ana.", "It is at ", "four", ", with Ana."),
            ("Wait... `it` is **here**", "Wait… it is ", "here", ""),
            ("**Ana** and **Bo**", "", "Ana", " and Bo"),
        ] {
            let speech = come(text, Voice::Said);
            assert_eq!(speech.text, [format!("{before}{word}{after}")]);
            let from = SIDE + wide(before, Style::Large);
            let to = from + wide(word, Style::Heading);
            let [left, right, ..] = inked(&speech, look.stressed());
            assert!(left > from - 1.0 && left < from + 3.0, "{text}: {left} and not {from}");
            assert!(right < to + 1.0 && right > to - 3.0, "{text}: {right} and not {to}");
            let all = to - SIDE + wide(after, Style::Large);
            assert!(
                (speech.flow.width(speech.flow.along(1.0)) - all).abs() < 1.0,
                "{text}: {all}"
            );
        }
        let plain = come("It is at four, with Ana.", Voice::Said);
        assert_eq!(inked(&plain, look.stressed())[1], 0.0);
        // What went wrong has that ink for all of it, and no part is heavier.
        let warns = come("It is at **four**, with Ana.", Voice::Warns);
        assert_eq!((warns.size(1.0), &warns.text), (plain.size(1.0), &plain.text));
    }

    #[test]
    fn it_stands_out_on_all_of_its_lines_and_from_the_right_too() {
        let look = Look::default();
        let rows = |speech: &Speech| {
            let [_, _, top, bottom] = inked(speech, look.stressed());
            [top, bottom].map(|place| ((place - speech.rows.at(0.0)) / speech.rows.letters.pitch) as usize)
        };
        let name = "the third budget of the design team for the new year";
        let two = come(
            &format!("The newest one that I can find here is **{name}**, from Monday."),
            Voice::Said,
        );
        assert_eq!((two.lines.len(), rows(&two)), (2, [0, 1]));
        let long = come(&format!("{FOUND} It is **{name}, and {name}**. {FOUND}"), Voice::Said);
        assert_eq!((long.style, long.lines.len(), rows(&long)), (Style::Body, 4, [1, 2]));
        let hebrew = come("הפגישה הבאה ב־**16:00**, בחדר", Voice::Said);
        let [left, right, ..] = inked(&hebrew, look.stressed());
        let wide = hebrew.size(1.0).w;
        assert!(
            left > SIDE + 20.0 && right < wide - SIDE - 60.0 && right > left + 20.0,
            "{left} {right} of {wide}"
        );
    }

    /// What there is of the lines under it: on which of its own, and from
    /// where to where on the glass.
    fn under(speech: &Speech) -> Vec<(usize, [f64; 2])> {
        let all = speech.lines.iter().enumerate();
        let under = all.flat_map(|(n, line)| {
            let left = line.layer.position().x;
            let bars = line.bars.iter().map(|(bar, _)| &bar.layer);
            let there = bars.filter(|bar| !bar.isHidden()).map(|bar| bar.frame());
            there.map(move |bar| (n, [left + bar.min().x, left + bar.max().x]))
        });
        under.collect()
    }

    #[test]
    fn a_line_lies_under_what_an_answer_is_about_on_all_of_its_lines() {
        let look = Look::default();
        let two = "I have found it: **the third budget of the design team**, which is from last Monday.";
        for (text, rows) in [
            ("It is at **four,** with Ana.", &[0][..]),
            ("**Ana** and **Bo**", &[0]),
            ("**Ana** is here. **Bo** is not.", &[0, 0]),
            (two, &[0, 1]),
            ("הפגישה הבאה ב־**16:00**, בחדר", &[0]),
        ] {
            let speech = come(text, Voice::Said);
            let lines = under(&speech);
            assert_eq!(lines.iter().map(|(row, _)| *row).collect::<Vec<_>>(), rows, "{text}");
            // From the first of its letters to the last.
            let ink = inked(&speech, look.stressed());
            let ends = |ends: [f64; 2], (_, line): &(usize, [f64; 2])| [ends[0].min(line[0]), ends[1].max(line[1])];
            let [from, to] = lines.iter().fold([f64::MAX, 0.0], ends);
            assert!(from <= ink[0] && ink[0] - from < 3.0, "{text}: {from} {ink:?}");
            assert!(to >= ink[1] && to - ink[1] < 3.0, "{text}: {to} {ink:?}");
        }
        let long = "It is **the third budget of the design team for the new year**.";
        assert!(under(&come(long, Voice::Said)).is_empty(), "these are not a few words");
        for voice in [Voice::Warns, Voice::Heard, Voice::Typed, Voice::Hints] {
            assert!(under(&come("It is at **four**.", voice)).is_empty(), "{voice:?}");
        }
    }

    #[test]
    fn a_line_grows_once_its_word_is_there_and_only_once() {
        let canvas = |is_still: bool| Canvas {
            look: Look {
                is_still,
                ..Look::default()
            },
            scale: 2.0,
            still_at: None,
        };
        let start = Instant::now();
        let ms = |ms: u64| start + Duration::from_millis(ms);
        let first = Bubble::new("It is at **four**, with Ana", Voice::Said, None, start);
        let speech = Speech::new(canvas(false), &first, None);
        let long = |speech: &Speech, bubble: &Bubble, at: u64| {
            speech.fit(speech.size(bubble.come(ms(at))), LINE / 2.0);
            speech.show(bubble, bubble.come(ms(at)), ms(at));
            under(speech).first().map_or(0.0, |(_, [from, to])| to - from)
        };
        // The word is there after 13 letters of 14 ms.
        let all = long(&speech, &first, 600);
        assert_eq!([long(&speech, &first, 181), long(&speech, &first, 423)], [0.0, all]);
        assert!((long(&speech, &first, 302) - all / 2.0).abs() < 0.1);
        let more = Bubble::new(
            "It is at **four**, with Ana. Shall I come?",
            Voice::Said,
            Some(&first),
            ms(350),
        );
        let goes_on = Speech::new(canvas(false), &more, Some(&speech));
        let there = long(&speech, &first, 350);
        assert!(there > all / 2.0 && there < all, "{there} of {all}");
        assert!(
            (long(&goes_on, &more, 350) - there).abs() < 0.1,
            "it does not begin anew"
        );
        let still = Speech::new(canvas(true), &first, None);
        assert_eq!(long(&still, &first, 0), all, "without motion it is there at once");
    }

    fn cap(sign: char, name: &str) -> Cap {
        Cap {
            sign: Some(sign),
            name: name.into(),
        }
    }

    fn control_twice() -> Keys {
        Keys::Twice(cap('⌃', "control"))
    }

    const MUTED: [&str; 3] = ["Muted. Press ", "Control twice", " to unmute."];

    fn naming(text: [&str; 3], keys: Keys, before: Option<&Bubble>, now: Instant) -> Bubble {
        let mut bubble = Bubble::new(&text.concat(), Voice::Said, before, now);
        bubble.named = Some(Named::new(text, keys));
        bubble
    }

    fn moving() -> Canvas {
        Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: None,
        }
    }

    #[test]
    fn keys_take_the_place_of_what_they_are_called_and_their_line_gets_no_higher() {
        let together = Keys::Together(vec![cap('⌥', "option"), cap('⌘', "command")]);
        for (keys, shown) in [
            (control_twice(), "Muted. Press \u{FFFC}\u{A0}×2 to unmute."),
            (together, "Muted. Press \u{FFFC} to unmute."),
        ] {
            let speech = Speech::new(moving(), &naming(MUTED, keys.clone(), None, Instant::now()), None);
            assert_eq!(speech.text, [shown]);
            let words = Words::new(&shown.replace(KEYS, ""), Style::Large, WHITE);
            let room = speech.flow.width(speech.flow.along(1.0)) - words.typeset().width();
            assert!((room - SMALL.width(&keys)).abs() < 1.0, "{shown}: {room}");
            assert_eq!(speech.size(1.0).h, LINE);
        }
    }

    #[test]
    fn what_is_printed_on_a_key_has_the_ink_of_no_answer() {
        let start = Instant::now();
        let bubble = naming(MUTED, control_twice(), None, start);
        let speech = Speech::new(moving(), &bubble, None);
        speech.fit(speech.size(1.0), LINE / 2.0);
        speech.show(&bubble, 1.0, start + Duration::from_secs(9));
        let look = Look::default();
        let before = Words::new(MUTED[0], Style::Large, WHITE).typeset().width();
        let [from, to] = [0.0, SMALL.width(&control_twice())].map(|wide| SIDE + before + wide);
        let [left, right, top, bottom] = inked(&speech, look.ink());
        let across = [from, left, right, to];
        assert!(across.is_sorted_by(|one, next| one < next), "{across:?}");
        let down = [12.0, top, bottom, LINE - 12.0];
        assert!(down.is_sorted_by(|one, next| one < next), "{down:?}");
    }

    #[test]
    fn keys_come_as_a_whole_where_there_is_glass_under_them() {
        let start = Instant::now();
        let bubble = naming(MUTED, control_twice(), None, start);
        let speech = Speech::new(moving(), &bubble, None);
        let (keys, end) = speech.lines[0].keys.as_ref().unwrap();
        let place = keys.frame();
        let seen: Vec<f32> = (0..=200)
            .map(|step| {
                let come = f64::from(step) / 200.0;
                let glass = speech.size(come);
                speech.fit(glass, LINE / 2.0);
                speech.show(&bubble, come, start);
                assert_eq!(keys.frame(), place, "they do not move");
                assert!(keys.opacity() == 0.0 || SIDE + end <= glass.w - SIDE, "at {come}");
                keys.opacity()
            })
            .collect();
        assert!((seen[0], seen[200]) == (0.0, 1.0) && seen.is_sorted(), "{seen:?}");
        let ways = seen.iter().filter(|seen| **seen > 0.0 && **seen < 1.0).count();
        assert!(ways > 3, "they do not jump: {seen:?}");
    }

    #[test]
    fn what_is_said_once_more_goes_on_where_it_was_also_at_its_keys() {
        let start = Instant::now();
        let first = naming(MUTED, control_twice(), None, start);
        let wide = |text: &str| Words::new(text, Style::Large, WHITE).typeset().width();
        let keys = wide(MUTED[0]) + SMALL.width(&control_twice());
        // A letter takes 14 ms: 7 of them, half of what the keys are called,
        // and 2 after that.
        for (ms, from, sees) in [
            (100, wide("Muted. "), 0.0),
            (250, wide(MUTED[0]), 0.0),
            (400, keys + wide("\u{A0}×2 t"), 1.0),
        ] {
            let again = naming(MUTED, control_twice(), Some(&first), start + Duration::from_millis(ms));
            let speech = Speech::new(moving(), &again, None);
            let along = speech.flow.along(0.0);
            assert!((along - from).abs() < 1.0, "after {ms} ms: {along} and not {from}");
            speech.show(&again, 0.0, again.since);
            let (keys, _) = speech.lines[0].keys.as_ref().unwrap();
            assert_eq!(keys.opacity(), sees, "after {ms} ms");
        }
    }

    #[test]
    fn how_often_to_press_a_key_stays_with_it() {
        let mut lines = [0, 0];
        for (before, after) in (0..9).flat_map(|before| (0..9).map(move |after| (before, after))) {
            let before = format!("{}Press ", "or not ".repeat(before));
            let text = [&*before, "Control twice", &*" or not".repeat(after)];
            let bubble = naming(text, control_twice(), None, Instant::now());
            let speech = Speech::new(moving(), &bubble, None);
            let with_keys = speech.text.iter().position(|line| line.contains(KEYS)).unwrap();
            assert!(speech.text[with_keys].contains("×2"), "{:?}", speech.text);
            let there: Vec<bool> = speech.lines.iter().map(|line| line.keys.is_some()).collect();
            let expected: Vec<bool> = (0..there.len()).map(|n| n == with_keys).collect();
            assert_eq!(there, expected);
            lines[usize::from(with_keys > 0)] += 1;
        }
        assert!(
            lines.iter().all(|times| *times > 3),
            "on the first line and on others: {lines:?}"
        );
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
