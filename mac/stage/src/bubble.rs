//! What the companion says, and what it hears, in a bubble beside it.

use std::time::{Duration, Instant};

use crate::life::share;

/// One letter after another, and never longer than this in all.
const LETTER: Duration = Duration::from_millis(22);
const TYPING: Duration = Duration::from_millis(900);
/// Then there is time to read it: some, and more for each word.
const STAYS: Duration = Duration::from_secs(3);
const WORD: Duration = Duration::from_millis(40);
const FADES: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bubble {
    pub text: String,
    /// The user's own words as they are heard. They stay until something else
    /// takes their place, for more can come.
    pub is_heard: bool,
    pub since: Instant,
}

impl Bubble {
    /// How many characters show.
    pub fn typed(&self, now: Instant) -> usize {
        let letters = self.text.chars().count();
        let passed = now.saturating_duration_since(self.since);
        if self.is_heard || passed >= self.typing() {
            return letters;
        }
        (passed.as_nanos() * letters as u128 / self.typing().as_nanos()) as usize
    }

    pub fn opacity(&self, now: Instant) -> f64 {
        self.until().map_or(1.0, |until| 1.0 - share(until, FADES, now))
    }

    pub fn is_gone(&self, now: Instant) -> bool {
        self.until().is_some_and(|until| now >= until + FADES)
    }

    /// When it looks different the next time, as in `Life::changes`.
    pub fn changes(&self, now: Instant) -> Option<Instant> {
        let until = self.until().filter(|_| !self.is_gone(now))?;
        let is_typing = now < self.since + self.typing();
        Some(if is_typing { now } else { until.max(now) })
    }

    fn typing(&self) -> Duration {
        let letters = u32::try_from(self.text.chars().count()).unwrap_or(u32::MAX);
        LETTER.saturating_mul(letters).min(TYPING)
    }

    /// When it begins to fade. `None`: it stays.
    fn until(&self) -> Option<Instant> {
        let words = self.text.split_whitespace().count() as u32;
        (!self.is_heard).then(|| self.since + self.typing() + STAYS + WORD * words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn said(text: &str, since: Instant) -> Bubble {
        Bubble {
            text: text.to_owned(),
            is_heard: false,
            since,
        }
    }

    #[test]
    fn it_types_and_fades() {
        let start = Instant::now();
        let bubble = said("Found it. One result.", start + ms(100));
        for (at, typed) in [
            (0, 0),
            (100, 0),
            (121, 0),
            (122, 1),
            (320, 10),
            (561, 20),
            (562, 21),
            (5000, 21),
        ] {
            assert_eq!(bubble.typed(start + ms(at)), typed, "at {at} ms");
        }
        // Typed after 462 ms; three seconds and four words later it fades.
        for (at, opacity) in [(0, 1.0), (3722, 1.0), (3922, 0.5), (4122, 0.0)] {
            assert!((bubble.opacity(start + ms(at)) - opacity).abs() < 1e-6, "at {at} ms");
            assert_eq!(bubble.is_gone(start + ms(at)), at == 4122);
        }
    }

    #[test]
    fn a_long_one_is_typed_as_fast() {
        let start = Instant::now();
        let long = said(&"é".repeat(1000), start);
        assert!((490..=510).contains(&long.typed(start + ms(450))));
        assert_eq!(long.typed(start + ms(900)), 1000);
    }

    #[test]
    fn what_is_heard_shows_at_once_and_stays() {
        let start = Instant::now();
        let heard = Bubble {
            is_heard: true,
            ..said("open the", start)
        };
        assert_eq!(heard.typed(start), 8);
        let late = start + Duration::from_secs(1000);
        assert!(!heard.is_gone(late) && heard.opacity(late) == 1.0);
        assert_eq!(heard.changes(start), None);
    }

    #[test]
    fn it_tells_when_it_changes_next() {
        let start = Instant::now();
        let bubble = said("One two", start);
        // 154 ms to type it, 3080 ms to read it.
        for (at, next) in [
            (0, Some(0)),
            (153, Some(153)),
            (154, Some(3234)),
            (3300, Some(3300)),
            (3634, None),
        ] {
            assert_eq!(
                bubble.changes(start + ms(at)),
                next.map(|next| start + ms(next)),
                "at {at} ms"
            );
        }
    }
}
