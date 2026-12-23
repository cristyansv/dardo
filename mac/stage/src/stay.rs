//! How long something stays that is there to be read: as long as that takes,
//! and for as long as the pointer is on it.

use std::time::{Duration, Instant};

/// A moment to find it, and a little for each letter.
const FINDS: Duration = Duration::from_secs(3);
const LETTER: Duration = Duration::from_millis(60);
/// Once the pointer has left it.
const AFTER: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stay {
    /// `None`: whoever put it there takes it away.
    until: Option<Instant>,
    is_held: bool,
}

impl Stay {
    pub fn of(lasts: Duration, since: Instant) -> Stay {
        Stay {
            until: Some(since + lasts),
            is_held: false,
        }
    }

    pub fn for_good() -> Stay {
        Stay {
            until: None,
            is_held: false,
        }
    }

    /// From now on so long, and as long as the pointer is on it. `None`: for
    /// good.
    pub fn last(&mut self, lasts: Option<Duration>, now: Instant) {
        self.until = lasts.map(|lasts| now + lasts);
    }

    pub fn to_read(text: &str, since: Instant) -> Stay {
        let letters = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
        Stay::of(FINDS + LETTER.saturating_mul(letters), since)
    }

    /// Whether the pointer is on it now.
    pub fn point(&mut self, is_on: bool, now: Instant) {
        if self.is_held && !is_on {
            self.until = self.until.map(|until| until.max(now + AFTER));
        }
        self.is_held = is_on;
    }

    pub fn is_held(self) -> bool {
        self.is_held
    }

    /// `None`: nobody knows, as while the pointer is on it.
    pub fn until(self) -> Option<Instant> {
        self.until.filter(|_| !self.is_held)
    }

    /// Since when it is over. `None`: it is not.
    pub fn over(self, now: Instant) -> Option<Instant> {
        self.until().filter(|until| now >= *until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_as_long_as_it_takes_to_read_it() {
        let start = Instant::now();
        for (text, ms) in [("", 3000), ("Done.", 3300), (&*"é".repeat(100), 9000)] {
            let stay = Stay::to_read(text, start);
            assert_eq!(stay.until(), Some(start + Duration::from_millis(ms)), "{text}");
            assert_eq!(stay.over(start + Duration::from_millis(ms - 1)), None);
            assert_eq!(stay.over(start + Duration::from_secs(60)), stay.until());
        }
    }

    #[test]
    fn it_waits_for_the_pointer_and_a_moment_more() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut stay = Stay::to_read("", start);
        stay.point(true, at(1));
        assert_eq!((stay.is_held(), stay.until(), stay.over(at(600))), (true, None, None));
        stay.point(false, at(600));
        stay.point(false, at(602));
        assert_eq!(stay.until(), Some(at(603)), "3 seconds after it left");
        let mut long = Stay::of(Duration::from_secs(60), start);
        long.point(true, at(1));
        long.point(false, at(2));
        assert_eq!(long.until(), Some(at(60)), "it takes nothing away");
    }

    #[test]
    fn it_can_be_said_again_how_long_it_stays() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut stay = Stay::for_good();
        stay.last(Some(Duration::from_secs(4)), at(10));
        assert_eq!(stay.until(), Some(at(14)));
        stay.point(true, at(11));
        stay.last(Some(Duration::from_secs(8)), at(12));
        assert_eq!(stay.until(), None, "the pointer is still on it");
        stay.point(false, at(13));
        assert_eq!(stay.until(), Some(at(20)));
        stay.last(None, at(15));
        assert_eq!((stay.until(), stay.over(at(1000))), (None, None));
    }

    #[test]
    fn some_of_it_is_there_for_good() {
        let start = Instant::now();
        let late = start + Duration::from_secs(24 * 60 * 60);
        let mut stay = Stay::for_good();
        for is_on in [true, false] {
            stay.point(is_on, start);
            assert_eq!((stay.until(), stay.over(late)), (None, None));
        }
    }
}
