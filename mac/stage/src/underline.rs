//! The line under what an answer is about. It comes after the words, so that
//! their sentence does not move: once they are there, it grows from the first
//! letter to the last.

use std::ops::Range;
use std::time::{Duration, Instant};

use freefall_system::Rect;

use crate::life::share;

/// How thick it is.
const THICK: f64 = 2.0;
/// How far it is under what the letters stand on, for each point that their
/// capitals are high.
const UNDER: f64 = 0.3;
pub(crate) const GROWS: Duration = Duration::from_millis(240);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Underline {
    pub area: Rect,
    /// The first letter over it is at its right end.
    pub is_from_right: bool,
}

impl Underline {
    /// `letters`: from the first of them to the last. They stand on `base`, and
    /// their capitals are so high.
    pub fn new(letters: Range<f64>, base: f64, capitals: f64, is_from_right: bool) -> Underline {
        let long = letters.end - letters.start;
        Underline {
            area: Rect::new(letters.start, base + UNDER * capitals, long, THICK),
            is_from_right,
        }
    }

    /// Where so much of it is. It begins as a dot.
    pub fn grown(self, share: f64) -> Rect {
        let dot = if share > 0.0 { self.area.h } else { 0.0 };
        let long = (self.area.w * share).max(dot);
        let from = if self.is_from_right {
            self.area.right() - long
        } else {
            self.area.x
        };
        Rect::new(from, self.area.y, long, self.area.h)
    }
}

/// How much of it is there. Its words are since then, and `None` is from the
/// first moment.
pub(crate) fn grown(there: Option<Instant>, now: Instant) -> f64 {
    there.map_or(1.0, |there| drawn(share(there, GROWS, now)))
}

/// As with a pen, which sets off softly and comes to rest.
fn drawn(share: f64) -> f64 {
    share * share * (3.0 - 2.0 * share)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lettering::{BODY, HEADING, LARGE};

    #[test]
    fn it_lies_as_far_under_large_letters_as_under_small_ones() {
        for letters in [LARGE, HEADING, BODY] {
            let (base, capitals) = (letters.base(), letters.capitals());
            let line = Underline::new(20.0..65.0, base, capitals, false).area;
            assert_eq!((line.x, line.w, line.h), (20.0, 45.0, 2.0));
            let under = (line.y - base) / capitals;
            assert!((under - 3.6 / 12.0).abs() < 1e-9, "{under}");
            assert!(line.bottom() < letters.pitch, "the next line is free of it");
        }
    }

    #[test]
    fn it_grows_from_the_first_letter() {
        let line = |is_from_right| Underline::new(20.0..60.0, 10.0, 10.0, is_from_right);
        for (share, long) in [(0.0, 0.0), (0.01, 2.0), (0.25, 10.0), (1.0, 40.0)] {
            let there = line(false).grown(share);
            assert_eq!((there.x, there.w), (20.0, long));
            let there = line(true).grown(share);
            assert_eq!((there.right(), there.w), (60.0, long), "it is read from the right");
        }
        assert_eq!(line(true).grown(1.0), line(false).area);
    }

    #[test]
    fn it_waits_for_its_words_and_takes_a_moment() {
        let there = Instant::now() + Duration::from_secs(1);
        let at = |ms: u64| grown(Some(there), there + Duration::from_millis(ms));
        assert_eq!(grown(Some(there), there - Duration::from_millis(500)), 0.0);
        assert_eq!([at(0), at(240), at(5000)], [0.0, 1.0, 1.0]);
        assert!((at(120) - 0.5).abs() < 1e-9);
        let all: Vec<f64> = (0..=24).map(|n| at(10 * n)).collect();
        assert!(all.windows(2).all(|pair| pair[0] < pair[1]), "{all:?}");
        assert_eq!(grown(None, there), 1.0, "without motion it is there at once");
    }
}
