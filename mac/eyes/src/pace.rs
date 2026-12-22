//! When one more picture is worth a look. The stream brings one with every
//! change of the screen, and each look costs: an app is asked who has the
//! keys, and all of the picture is compared and packed.

use std::time::{Duration, Instant};

/// How long after the hands did something every picture may be the one that
/// shows it.
const AFTERMATH: Duration = Duration::from_millis(1500);

/// When the hands were last at work: now, while they are. `None`: never.
pub type Acted = Box<dyn Fn() -> Option<Instant> + Send>;

pub(crate) struct Pace {
    /// From one look to the next while nobody waits for a picture.
    pause: Duration,
    acted: Acted,
    looked: Option<Instant>,
}

impl Pace {
    /// `most`: pictures a second while nobody waits for one.
    pub fn new(most: u32, acted: Acted) -> Pace {
        Pace {
            pause: Duration::from_secs(1) / most.max(1),
            acted,
            looked: None,
        }
    }

    /// From when on the next picture counts.
    pub fn opens(&self, now: Instant) -> Instant {
        let is_awaited = || (self.acted)().is_some_and(|acted| now < acted + AFTERMATH);
        match self.looked {
            Some(looked) if !is_awaited() => looked + self.pause,
            _ => now,
        }
    }

    pub fn looks(&mut self, now: Instant) {
        self.looked = Some(now);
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
}
