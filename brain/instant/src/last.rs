//! What the agent did last. Right after it, "more", "back up" or "the next
//! one" says enough.

use freefall_lines::keys::{Key, is_media};
use freefall_lines::{Command, Verb};

use crate::Intent;
use crate::orders::by_steps;
use crate::pattern::fits;
use crate::scroll::ANOTHER_PAGE;

/// How many seconds such a word is still about it.
const FRESH: f64 = 15.0;
const ONE_LINE: f64 = 40.0;

const SAME: &[&str] = &["again|more|mas", "once more", "one more time", "otra vez"];
const ANOTHER: &[&str] = &["another [one]", "otra"];
const UP: &[&str] = &["up", "sube [mas]", "sigue subiendo"];
const DOWN: &[&str] = &["down", "baja [mas]", "sigue bajando"];

/// Only of a page.
const FURTHER: &[&str] = &["keep scrolling", "scroll more"];
const FURTHER_UP: &[&str] = &["[mas] arriba"];
const FURTHER_DOWN: &[&str] = &["[mas] abajo"];
/// Only of the sound and the brightness: after a page, "súbelo" is about a
/// file.
const LOUDER: &[&str] = &["subelo|subela [mas]", "mas alto|alta|fuerte"];
const SOFTER: &[&str] = &["bajalo|bajala [mas]", "mas bajo|baja|flojo"];
/// Only of songs. Not "otra vez": that may be the same song.
const NEXT: &[&str] = &["next [one]", "[la] siguiente"];
const PREVIOUS: &[&str] = &["previous [one]", "[la] anterior"];
const PLAY: &[&str] = &["play", "dale al play"];

/// The keys for less and for more.
const LEVELS: [[Key; 2]; 2] = [["volumedown", "volumeup"], ["brightnessdown", "brightnessup"]];

/// One line that ran, whoever asked for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Last {
    /// In seconds, on the clock of [`Situation::now`](crate::Situation::now).
    at: f64,
    act: Act,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Act {
    Scroll {
        dx: i64,
        dy: i64,
    },
    Key(Key),
    /// It showed something of its own: a card, a bubble, a drawing.
    Shows,
    /// There is no more of it to ask for. "Close it" is about what it brought.
    Else,
}

impl Last {
    /// `None`: no words are about it.
    pub fn of(line: &Command, at: f64) -> Option<Last> {
        let media = |keys: &[Key]| keys.iter().find(|key| is_media(key)).map(|key| Act::Key(key));
        let act = match &line.verb {
            &Verb::Scroll { by: (dx, dy), .. } if (dx, dy) != (0, 0) => Act::Scroll { dx, dy },
            Verb::Press(keys) => media(keys).unwrap_or(Act::Else),
            Verb::Draw(_) | Verb::Point(..) => Act::Shows,
            Verb::Clear => Act::Else,
            _ if line.acts() => Act::Else,
            _ => return None,
        };
        Some(Last { at, act })
    }

    /// It said something, in a bubble.
    pub fn said(at: f64) -> Last {
        Last { at, act: Act::Shows }
    }

    /// The one of the two that the next words are about: after a page came up
    /// and "Here it is", "close it" means the page.
    pub fn after(self, before: Option<Last>) -> Last {
        let did_more = |before: &Last| before.act != Act::Shows && before.is_fresh(self.at);
        match self.act {
            Act::Shows => before.filter(did_more).unwrap_or(self),
            _ => self,
        }
    }

    /// What it did last was to show something of its own.
    pub fn shows(&self) -> bool {
        self.act == Act::Shows
    }

    pub fn is_fresh(&self, now: f64) -> bool {
        (0.0..=FRESH).contains(&(now - self.at))
    }

    /// What the words ask for after it. `little`: they also said "a bit".
    pub fn more(self, words: &[&str], little: bool) -> Option<Intent> {
        let says = |ways: &[&[&str]]| ways.concat().iter().any(|pattern| fits(pattern, words));
        let key = match self.act {
            Act::Scroll { dx, dy } => {
                let size = dx.abs().max(dy.abs());
                let (dx, dy) = if says(&[SAME, ANOTHER, ANOTHER_PAGE, FURTHER]) {
                    (dx, dy)
                } else if says(&[DOWN, FURTHER_DOWN]) {
                    (0, size)
                } else if says(&[UP, FURTHER_UP]) {
                    (0, -size)
                } else {
                    return None;
                };
                let share = if little { 0.5 } else { 1.0 };
                let (dx, dy) = (part(dx, share), part(dy, share));
                return Some(Intent::Scroll { dx, dy });
            }
            Act::Key(key) => key,
            Act::Shows | Act::Else => return None,
        };
        if let Some([less, more]) = level(key) {
            let key = if says(&[SAME]) {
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

    /// After a song, "baja un poco" may be about the sound or about the page.
    pub fn is_unclear(self, words: &[&str]) -> bool {
        let is_up_or_down = || [UP, DOWN].concat().iter().any(|pattern| fits(pattern, words));
        matches!(self.act, Act::Key(key) if level(key).is_none()) && is_up_or_down()
    }
}

/// The two keys it is one of, when it changes how much there is of something.
fn level(key: Key) -> Option<[Key; 2]> {
    LEVELS.into_iter().find(|keys| keys.contains(&key))
}

/// A share of a distance, and at least a line.
fn part(by: i64, share: f64) -> i64 {
    match by {
        0 => 0,
        by => {
            let size = (by as f64 * share).abs().round_ties_even().max(ONE_LINE);
            size.copysign(by as f64) as i64
        }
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
    }

    #[test]
    fn a_line_that_does_nothing_is_not_the_last_one() {
        for text in ["wait 100", "move 1 1", "note \"x\"", "inspect 1 1 9 9"] {
            assert_eq!(Last::of(&line(text), 0.0), None, "{text}");
        }
    }
}
