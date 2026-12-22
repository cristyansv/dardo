//! The phrases themselves.

use freefall_kernel::Platform;
use freefall_lines::commands::MAX_TYPE_CHARS;
use freefall_lines::keys::parse_combo;
use freefall_pycompat::text::{int, is_printable, len, lower, split, strip};
use freefall_pycompat::unicode::without_marks;

use crate::Intent;
use crate::link::link;
use crate::shortcut::Shortcut;
use crate::words::{is_task, is_word, quoted, split_first, without_courtesies, without_first, without_last};

/// How many seconds "again" still means the last scroll.
const AGAIN_WITHIN: f64 = 15.0;
/// Three lines of a page, in pixels of a frame.
const NOTCH: i64 = 120;
const ONE_LINE: f64 = 40.0;
const MAX_NOTCHES: i64 = 30;
const MAX_PAGES: i64 = 10;
/// Of an app or a folder. Longer ones are for the model.
const MAX_NAME: usize = 60;
const MAX_NAME_WORDS: usize = 4;
const MAX_KEYS: usize = 5;
/// Around a text to type.
const ROOM_FOR_THE_VERB: usize = 16;
const QUOTATION_MARKS: [char; 7] = ['"', '\'', '“', '”', '‘', '«', '»'];

/// What the words alone do not say.
#[derive(Debug, Clone, Copy)]
pub struct Situation<'a> {
    pub platform: Platform,
    /// The app that input goes to, when it is known.
    pub app: Option<&'a str>,
    /// In seconds, on the clock of [`Scrolled::at`].
    pub now: f64,
    pub last_scroll: Option<Scrolled>,
}

/// A scroll that ran, whoever asked for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrolled {
    pub at: f64,
    pub dx: i64,
    pub dy: i64,
}

impl Situation<'_> {
    /// The scroll that "again" is about.
    fn recent_scroll(&self) -> Option<Scrolled> {
        let ago = |scroll: &Scrolled| self.now - scroll.at;
        self.last_scroll
            .filter(|scroll| (0.0..=AGAIN_WITHIN).contains(&ago(scroll)) && (scroll.dx, scroll.dy) != (0, 0))
    }
}

impl Scrolled {
    /// A share of it, and at least a line.
    fn again(self, share: f64) -> Intent {
        let part = |by: i64| match by {
            0 => 0,
            by => {
                let size = (by as f64 * share).abs().round_ties_even().max(ONE_LINE);
                size.copysign(by as f64) as i64
            }
        };
        Intent::Scroll {
            dx: part(self.dx),
            dy: part(self.dy),
        }
    }
}

/// The command that `text` asks for. `None`: it is a task for the model.
pub fn recognize(text: &str, situation: &Situation) -> Option<Intent> {
    let text = strip(text);
    if text.contains('\n') || len(text) > MAX_TYPE_CHARS + ROOM_FOR_THE_VERB {
        return None;
    }
    let request = without_courtesies(text);
    // Before the end of the sentence goes: it may belong to an address.
    let (verb, rest) = split_first(request);
    if verb.eq_ignore_ascii_case("open")
        && let Some(link) = link(rest)
    {
        return Some(Intent::Open(link));
    }
    let request = request.replace('’', "'");
    let request = strip(request.trim_end_matches([' ', '.', '!']));
    let low = lower(request);
    // Dictation and keyboards leave accents out, or write them apart.
    let bare = without_marks(low.trim_start_matches(['¡', '¿']));
    // Words in quotation marks are something to act on.
    if !request.contains(QUOTATION_MARKS)
        && let Some(shortcut) = Shortcut::named(&split(&bare))
    {
        let works = shortcut.works_in(situation.app);
        return works.then(|| Intent::Press(shortcut.keys(situation.platform).into()));
    }
    let (_, rest) = split_first(request);
    let words = split(&low);
    match words.as_slice() {
        ["type", _, ..] => text_to_type(rest).map(Intent::Type),
        ["open", _, ..] => name_to_open(rest).map(Intent::Open),
        ["press", _, ..] => chord(rest, situation.platform).map(Intent::Press),
        words => scroll(words)
            .or_else(|| again(words, situation.recent_scroll()))
            .or_else(|| tab_or_zoom(words, situation.platform))
            .or_else(|| click(words)),
    }
}

fn text_to_type(said: &str) -> Option<String> {
    let text = match quoted(said) {
        Some(text) => text,
        None if is_task(said) => return None,
        None => said,
    };
    let fits = !text.is_empty() && len(text) <= MAX_TYPE_CHARS && is_printable(text);
    fits.then(|| text.to_owned())
}

fn name_to_open(said: &str) -> Option<String> {
    let name = without_first(said, &["the", "my"]);
    let name = without_last(name, &["app", "application"]);
    let name = without_last(name, &["folder"]);
    let is_name = name.chars().all(|c| is_word(c) || " .'&+~/-".contains(c));
    let fits = len(name) <= MAX_NAME && split(name).len() <= MAX_NAME_WORDS;
    let is_nothing = ["tab", "window", "it", "up"].contains(&lower(name).as_str());
    (is_name && fits && !is_nothing && !is_task(name)).then(|| name.to_owned())
}

/// "cmd+shift+t", "command shift t", "the return key".
fn chord(said: &str, platform: Platform) -> Option<String> {
    let keys = without_last(without_first(said, &["the"]), &["key", "keys"]);
    let keys = keys.replace('+', " ");
    let keys = split(&keys);
    if keys.len() > MAX_KEYS {
        return None;
    }
    let keys = parse_combo(&keys.join("+"), platform == Platform::Windows)?.join("+");
    // Alone, these signs would not be read as a key.
    Some(match keys.as_str() {
        "," => "comma".into(),
        "+" => "plus".into(),
        "`" => "backtick".into(),
        _ => keys,
    })
}

fn scroll(words: &[&str]) -> Option<Intent> {
    let [verb, way, amount @ ..] = words else {
        return None;
    };
    let down = match *way {
        "down" => 1,
        "up" => -1,
        _ => return None,
    };
    let by_pages = || Some(Intent::ScrollPages(pages(amount)? * down as f64));
    let by_notches = || {
        let dy = notches(amount)? * NOTCH * down;
        Some(Intent::Scroll { dx: 0, dy })
    };
    match *verb {
        "scroll" => by_pages().or_else(by_notches),
        "go" | "move" => by_pages(),
        "page" if amount.is_empty() => Some(Intent::ScrollPages(down as f64)),
        _ => None,
    }
}

/// "half a page", "by 2 full screens".
fn pages(amount: &[&str]) -> Option<f64> {
    let [amount @ .., "page" | "pages" | "screen" | "screens"] = amount else {
        return None;
    };
    let count = match amount.strip_prefix(&["by"]).unwrap_or(amount) {
        ["half"] | ["half", "a"] | ["half", "of", "a"] => return Some(0.5),
        [count] | [count, "full" | "whole" | "entire"] => match *count {
            "a" | "one" => 1,
            "two" => 2,
            "three" => 3,
            "four" => 4,
            "five" => 5,
            digits => int(digits)?,
        },
        _ => return None,
    };
    (1..=MAX_PAGES).contains(&count).then_some(count as f64)
}

/// "a bit", "5", "by 3 steps", or nothing at all.
fn notches(amount: &[&str]) -> Option<i64> {
    match amount {
        [] | ["more"] => Some(3),
        ["a", "lot"] => Some(8),
        ["a", "bit" | "little"] | ["a", "little", "bit"] => Some(1),
        [count]
        | ["by", count]
        | [count, "times" | "notches" | "steps" | "lines"]
        | ["by", count, "times" | "notches" | "steps" | "lines"] => {
            int(count).filter(|count| (1..=MAX_NOTCHES).contains(count))
        }
        _ => None,
    }
}

fn again(words: &[&str], last: Option<Scrolled>) -> Option<Intent> {
    let share = match words {
        ["again" | "more" | "another"]
        | ["another", "one"]
        | ["once" | "scroll", "more"]
        | ["one", "more", "time"]
        | ["keep", "going" | "scrolling"] => 1.0,
        ["a", few @ .., "more"] | [few @ .., "more"] => match few {
            ["little" | "tiny" | "bit" | "wee"] | ["little" | "tiny" | "bit" | "wee", "bit"] => 0.5,
            _ => return None,
        },
        [which @ .., "page" | "screen"] => match which.strip_suffix(&["full"]).unwrap_or(which) {
            // This says by how much, also when nothing was scrolled before.
            ["another" | "next"] | ["one", "more"] => {
                return Some(last.map_or(Intent::ScrollPages(1.0), |last| last.again(1.0)));
            }
            _ => return None,
        },
        _ => return None,
    };
    Some(last?.again(share))
}

fn tab_or_zoom(words: &[&str], platform: Platform) -> Option<Intent> {
    let mac = platform == Platform::Macos;
    let keys = match words {
        ["zoom", "in"] if mac => "cmd+=",
        ["zoom", "in"] => "control+=",
        ["zoom", "out"] if mac => "cmd+-",
        ["zoom", "out"] => "control+-",
        ["go" | "switch", "to", which @ .., "tab"] | [which @ .., "tab"] => match which {
            ["next"] | ["the", "next"] => "control+tab",
            ["previous" | "prev"] | ["the", "previous" | "prev"] => "control+shift+tab",
            _ => return None,
        },
        _ => return None,
    };
    Some(Intent::Press(keys.into()))
}

fn click(words: &[&str]) -> Option<Intent> {
    let ([how @ .., "here" | "there" | "it" | "that"] | how) = words;
    match how {
        ["click"] => Some(Intent::Click),
        ["double", "click"] | ["double-click"] => Some(Intent::DoubleClick),
        ["right", "click"] | ["right-click"] => Some(Intent::RightClick),
        _ => None,
    }
}
