//! What the agent did last. Right after it, "more", "back up" or "the next
//! one" says enough.

use freefall_lines::keys::{Key, has_line_break, is_media};
use freefall_lines::{Command, Reach, Tab, Verb};

use crate::Intent;
use crate::orders::by_steps;
use crate::pattern::fits;
use crate::scroll::{A_BIT, ANOTHER_PAGE};
use crate::tab::numbered_again;

/// How many seconds such a word is still about it.
const FRESH: f64 = 15.0;
/// Before they say that a text may go, they read it.
const READS: f64 = 120.0;

const SAME: &[&str] = &["again|more|mas", "once more", "one more time", "otra vez"];
const ANOTHER: &[&str] = &["another [one]", "otra"];
const UP: &[&str] = &["up", "sube [mas]", "sigue subiendo"];
const DOWN: &[&str] = &["down", "baja [mas]", "sigue bajando"];

/// Only of a page.
const FURTHER: &[&str] = &["keep scrolling|going", "scroll more", "sigue"];
const FURTHER_UP: &[&str] = &["[mas|para|hacia] arriba"];
const FURTHER_DOWN: &[&str] = &["[mas|para|hacia] abajo"];
/// Only of the sound and the brightness: after a page, "súbelo" is about a
/// file.
const LOUDER: &[&str] = &["subelo|subela [mas]", "mas alto|alta|fuerte"];
const SOFTER: &[&str] = &["bajalo|bajala [mas]", "mas bajo|baja|flojo"];
/// Of songs, of tabs, and of the parts of a page. Not "otra vez": that may be the
/// same song.
const NEXT: &[&str] = &["[the] next [one]", "[la] siguiente"];
const PREVIOUS: &[&str] = &["[the] previous [one]", "[la] anterior"];
const PLAY: &[&str] = &["play", "dale al play"];
/// Of a text that waits to be sent.
const SEND_IT: &[&str] = &[
    "[and] [now] send it [now|off]",
    "[y] [ya] envialo|mandalo [ya|ahora]",
    "[y] dale a enviar",
];
/// So begins "send the report", too.
const SEND: &[&str] = &["[and] send", "[y] envia|manda|enviar [ya]"];

/// The keys for less and for more.
const LEVELS: [[Key; 2]; 2] = [["volumedown", "volumeup"], ["brightnessdown", "brightnessup"]];

/// One line that ran, whoever asked for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Last {
    /// In seconds, on the clock of [`Situation::now`](crate::Situation::now).
    at: f64,
    act: Act,
}

#[derive(Debug, Clone, PartialEq)]
enum Act {
    Scroll(Reach),
    Key(Key),
    /// It went to another tab of the same window, or to one of the terminal.
    Tabs {
        of_the_terminal: bool,
    },
    /// It wrote a text or put one there, and nothing sent it.
    Writes,
    /// It showed something of its own: a card, a bubble, a drawing.
    Shows,
    /// That stays until they close it.
    Stays,
    /// It clicked or dragged there. "A bit lower" may be about the place.
    Points,
    /// There is no more of it to ask for. "Close it" is about what it brought.
    Else,
}

impl Last {
    /// `None`: no words are about it.
    pub fn of(line: &Command, at: f64) -> Option<Last> {
        let media = |keys: &[Key]| keys.iter().find(|key| is_media(key)).map(|key| Act::Key(key));
        let act = match &line.verb {
            Verb::Scroll { by, .. } if *by != Reach::Pixels(0, 0) => Act::Scroll(by.clone()),
            Verb::Press(keys) if is_a_paste(keys) => Act::Writes,
            Verb::Press(keys) if goes_to_a_tab(keys) => Act::Tabs { of_the_terminal: false },
            Verb::Tab(Tab::OfTheTerminal(_)) => Act::Tabs { of_the_terminal: true },
            Verb::Press(keys) => media(keys).unwrap_or(Act::Else),
            Verb::Type(text) if !has_line_break(text) => Act::Writes,
            Verb::Draw(_) | Verb::Point(..) => Act::Shows,
            Verb::Clear => Act::Else,
            _ if line.acts() && line.point().is_some() => Act::Points,
            _ if line.acts() => Act::Else,
            _ => return None,
        };
        Some(Last { at, act })
    }

    /// It said something, in a bubble.
    pub fn said(at: f64) -> Last {
        Last { at, act: Act::Shows }
    }

    /// It showed what stays on the screen until they close it.
    pub fn stays(at: f64) -> Last {
        Last { at, act: Act::Stays }
    }

    /// The one of the two that the next words are about: after a page came up
    /// and "Here it is", "close it" means the page.
    pub fn after(self, before: Option<Last>) -> Last {
        let did_more = |before: &Last| !before.shows() && before.is_fresh(self.at);
        match self.act {
            Act::Shows => before.filter(did_more).unwrap_or(self),
            _ => self,
        }
    }

    /// What it did last was to show something of its own.
    pub fn shows(&self) -> bool {
        matches!(self.act, Act::Shows | Act::Stays)
    }

    /// It is there until they close it.
    pub fn is_open(&self) -> bool {
        self.act == Act::Stays
    }

    /// It wrote a text that nobody has sent yet.
    pub fn waits(&self) -> bool {
        self.act == Act::Writes
    }

    pub fn is_fresh(&self, now: f64) -> bool {
        let lasts = match self.act {
            Act::Stays => f64::INFINITY,
            Act::Writes => READS,
            _ => FRESH,
        };
        (0.0..=lasts).contains(&(now - self.at))
    }

    /// What the words ask for after it. `little`: they also said "a bit".
    pub fn more(&self, words: &[&str], little: bool) -> Option<Intent> {
        let says = |ways: &[&[&str]]| ways.concat().iter().any(|pattern| fits(pattern, words));
        // "Un poquito."
        let is_the_same = || says(&[SAME]) || little && words.is_empty();
        let key = match &self.act {
            Act::Scroll(by) => {
                let far = if little { A_BIT } else { 1.0 };
                let is_by_sections = matches!(by, Reach::NextSection | Reach::PreviousSection);
                let by = if is_by_sections && says(&[NEXT]) {
                    Reach::NextSection
                } else if is_by_sections && says(&[PREVIOUS]) {
                    Reach::PreviousSection
                } else if says(&[DOWN, FURTHER_DOWN]) {
                    Reach::Pages(far)
                } else if says(&[UP, FURTHER_UP]) {
                    Reach::Pages(-far)
                } else if !is_the_same() && !says(&[ANOTHER, ANOTHER_PAGE, FURTHER]) {
                    return None;
                } else if way(by) != 0.0 && (little || says(&[ANOTHER_PAGE])) {
                    Reach::Pages(way(by) * far)
                } else {
                    by.clone()
                };
                return Some(Intent::Scroll(by));
            }
            Act::Key(key) => *key,
            Act::Tabs { .. } if little => return None,
            Act::Tabs { .. } if says(&[NEXT]) => return Some(Intent::Press("control+tab".into())),
            Act::Tabs { .. } if says(&[PREVIOUS]) => return Some(Intent::Press("control+shift+tab".into())),
            Act::Tabs { of_the_terminal } => return numbered_again(words, *of_the_terminal),
            Act::Writes => {
                let may_go_on = says(&[SEND]);
                return (may_go_on || says(&[SEND_IT])).then_some(Intent::Send { may_go_on });
            }
            Act::Shows | Act::Stays | Act::Points | Act::Else => return None,
        };
        if let Some([less, more]) = level(key) {
            let key = if is_the_same() {
                key
            } else if says(&[DOWN, SOFTER]) {
                less
            } else if says(&[UP, LOUDER]) {
                more
            } else {
                return None;
            };
            return Some(by_steps(key, little));
        }
        let song = match key {
            "nexttrack" | "previoustrack" if says(&[NEXT]) => "nexttrack",
            "nexttrack" | "previoustrack" if says(&[PREVIOUS]) => "previoustrack",
            "nexttrack" | "previoustrack" if says(&[ANOTHER]) => key,
            "playpause" if says(&[PLAY]) => key,
            _ => return None,
        };
        Some(Intent::Press(song.into()))
    }

    /// After a song, "baja un poco" may be about the sound or about the page, and
    /// after a click "un poco más abajo" is about where that was.
    pub fn is_unclear(&self, words: &[&str]) -> bool {
        let says = |ways: [&[&str]; 2]| ways.concat().iter().any(|pattern| fits(pattern, words));
        match self.act {
            Act::Key(key) => level(key).is_none() && says([UP, DOWN]),
            Act::Points => says([FURTHER_UP, FURTHER_DOWN]),
            _ => false,
        }
    }
}

/// A text, or a picture for a program in a terminal.
fn is_a_paste(keys: &[Key]) -> bool {
    matches!(keys, ["cmd" | "control", "v"])
}

fn goes_to_a_tab(keys: &[Key]) -> bool {
    match keys {
        ["control", "tab"] | ["control", "shift", "tab"] => true,
        ["cmd", key] => key.starts_with(|c: char| c.is_ascii_digit()),
        _ => false,
    }
}

/// The two keys it is one of, when it changes how much there is of something.
fn level(key: Key) -> Option<[Key; 2]> {
    LEVELS.into_iter().find(|keys| keys.contains(&key))
}

/// 1 is down, -1 is up, and 0 is neither.
fn way(by: &Reach) -> f64 {
    match *by {
        Reach::Pixels(_, down) => down.signum() as f64,
        Reach::Pages(pages) => pages.signum(),
        Reach::Bottom | Reach::NextSection => 1.0,
        Reach::Top | Reach::PreviousSection => -1.0,
        Reach::Words(_) => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use freefall_lines::testing::line;

    use super::*;

    #[test]
    fn words_are_about_what_it_did_before_it_said_so() {
        let opened = |at| Last::of(&line("open \"Notes\""), at);
        assert_eq!(Last::said(11.0).after(opened(10.0)), opened(10.0).unwrap());
        assert_eq!(
            Last::said(26.0).after(opened(10.0)),
            Last::said(26.0),
            "that was long ago"
        );
        assert_eq!(Last::said(11.0).after(Some(Last::said(10.0))), Last::said(11.0));
        assert_eq!(
            opened(12.0).unwrap().after(Some(Last::said(11.0))),
            opened(12.0).unwrap()
        );
        assert_eq!(Last::said(1.0).after(None), Last::said(1.0));
        // A card that stays is what they see last.
        assert_eq!(Last::stays(11.0).after(opened(10.0)), Last::stays(11.0));
        assert_eq!(Last::said(12.0).after(Some(Last::stays(11.0))), Last::said(12.0));
    }

    #[test]
    fn a_text_is_read_before_it_goes() {
        let wrote = |text: &str| Last::of(&line(&format!("type {text:?}")), 0.0).unwrap();
        assert!(wrote("hello").is_fresh(120.0) && !wrote("hello").is_fresh(121.0));
        assert!(!wrote("hello\n").is_fresh(16.0), "it is sent");
    }

    #[test]
    fn a_line_that_does_nothing_is_not_the_last_one() {
        for text in ["wait 100", "move 1 1", "note \"x\"", "inspect 1 1 9 9"] {
            assert_eq!(Last::of(&line(text), 0.0), None, "{text}");
        }
    }
}
