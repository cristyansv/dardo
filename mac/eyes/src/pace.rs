//! When one more picture is worth a look. The stream brings one with every
//! change of the screen, and each look costs: an app is asked who has the
//! keys, and all of the picture is compared and packed.

use std::time::{Duration, Instant};

/// How long after the hands did something, and after the first change that
/// followed, every picture may be the one that shows it.
const AFTERMATH: Duration = Duration::from_millis(1500);

/// When the hands were last at work: now, while they are. `None`: never.
pub type Acted = Box<dyn Fn() -> Option<Instant> + Send>;

pub(crate) struct Pace {
    /// From one look to the next while nobody waits for a picture.
    pause: Duration,
    acted: Acted,
    /// The first change since then.
    answered: Option<Instant>,
    looked: Option<Instant>,
}

impl Pace {
    /// `most`: pictures a second while nobody waits for one.
    pub fn new(most: u32, acted: Acted) -> Pace {
        Pace {
            pause: Duration::from_secs(1) / most.max(1),
            acted,
            answered: None,
            looked: None,
        }
    }

    /// From when on the next picture counts.
    pub fn opens(&self, now: Instant) -> Instant {
        let last = || (self.acted)().max(self.answered);
        let is_awaited = || last().is_some_and(|last| now < last + AFTERMATH);
        match self.looked {
            Some(looked) if !is_awaited() => looked + self.pause,
            _ => now,
        }
    }

    pub fn looks(&mut self, now: Instant) {
        self.looked = Some(now);
    }

    /// A picture shows something new.
    pub fn changes(&mut self, at: Instant) {
        if self.answered < (self.acted)() {
            self.answered = Some(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_counts_four_times_a_second_and_always_after_the_hands_did_something() {
        let start = Instant::now();
        let at = move |ms| start + Duration::from_millis(ms);
        let opens = |acted: Option<u64>, now| {
            let mut pace = Pace::new(4, Box::new(move || acted.map(at)));
            assert_eq!(pace.opens(at(now)), at(now), "the first one");
            pace.looks(at(1000));
            pace.opens(at(now))
        };
        assert_eq!(opens(None, 1100), at(1250));
        assert_eq!(opens(None, 1300), at(1250));
        assert_eq!(opens(Some(1050), 1100), at(1100));
        assert_eq!(opens(Some(0), 1499), at(1499));
        assert_eq!(opens(Some(0), 1500), at(1250));
        assert_eq!(opens(Some(100), 1100), at(1100), "it did so before the last look");
    }

    /// A server can take longer than that to answer a click.
    #[test]
    fn the_first_change_after_they_did_something_is_followed_as_closely() {
        let start = Instant::now();
        let at = move |ms| start + Duration::from_millis(ms);
        let opens = |acted: Option<u64>, changes: &[u64], now| {
            let mut pace = Pace::new(4, Box::new(move || acted.map(at)));
            for change in changes {
                pace.changes(at(*change));
            }
            pace.looks(at(now - 10));
            pace.opens(at(now)) == at(now)
        };
        assert!(opens(Some(1000), &[3000], 4499));
        assert!(!opens(Some(1000), &[3000], 4500));
        assert!(!opens(Some(1000), &[3000, 4400], 4500), "only the first one");
        assert!(!opens(Some(1000), &[900], 2500), "it is from before");
        assert!(opens(Some(1000), &[900, 3000], 3100));
        assert!(!opens(None, &[3000], 3100), "nobody did anything");
    }
}
