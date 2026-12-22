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
    Scroll { dx: i64, dy: i64 },
    Key(Key),
}

impl Last {
    /// `None`: it is nothing to ask more of.
    pub fn of(line: &Command, at: f64) -> Option<Last> {
        let act = match &line.verb {
            &Verb::Scroll { by: (dx, dy), .. } if (dx, dy) != (0, 0) => Act::Scroll { dx, dy },
            Verb::Press(keys) => Act::Key(keys.iter().find(|key| is_media(key))?),
            _ => return None,
        };
        Some(Last { at, act })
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
        let key = match key {
            "nexttrack" | "previoustrack" if says(&[NEXT]) => "nexttrack",
            "nexttrack" | "previoustrack" if says(&[PREVIOUS]) => "previoustrack",
            "nexttrack" | "previoustrack" if says(&[ANOTHER]) => key,
            "playpause" if says(&[PLAY]) => key,
            _ => return None,
        };
        (!little).then(|| Intent::Press(key.into()))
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
