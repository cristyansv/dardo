//! Words by the companion, whoever's they are: when their letters come, how
//! long the light on them lasts, and when they go.

use std::time::{Duration, Instant};

use crate::life::share;

/// The new letters come one after another, and all of them soon.
const LETTER: Duration = Duration::from_millis(14);
/// The light over the newest ones goes out after them.
const GLOWS: Duration = Duration::from_millis(500);
/// Then there is time to read what was said: some, and more for each word.
const STAYS: Duration = Duration::from_millis(2500);
const WORD: Duration = Duration::from_millis(160);
const LONGEST: Duration = Duration::from_secs(12);
/// What was written is in the app too.
const SEEN: Duration = Duration::from_millis(1500);
/// Who speaks may stop to think, and then goes on.
const WAITS: Duration = Duration::from_secs(6);

/// Whose words they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Voice {
    /// The user's own, as they are heard. More can come.
    Heard,
    /// The agent's, for the user.
    Said,
    /// The agent's, for an app.
    Typed,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bubble {
    pub text: String,
    pub voice: Voice,
    /// When it came up. Its words can be others since.
    pub up: Instant,
    /// Since when it has these words.
    pub since: Instant,
    /// How many of its letters were there before.
    pub known: usize,
}

impl Bubble {
    /// `before`: the one that is there now. Words go on from it when it has
    /// their beginning. Of what is heard, some of that can be other words now.
    pub fn new(text: &str, voice: Voice, before: Option<&Bubble>, now: Instant) -> Bubble {
        let goes_on = |before: &&Bubble| {
            let is_same = voice == Voice::Heard || text.starts_with(&before.text);
            before.voice == voice && is_same && !before.is_over(now)
        };
        let before = before.filter(goes_on);
        let same = |before: &Bubble| {
            let pairs = before.text.chars().zip(text.chars());
            pairs
                .take(before.shown(now))
                .take_while(|(old, new)| old == new)
                .count()
        };
        Bubble {
            text: text.to_owned(),
            voice,
            up: before.map_or(now, |before| before.up),
            since: now,
            known: before.map_or(0, same),
        }
    }

    /// How much of its new letters has come, from 0 to 1.
    pub fn come(&self, now: Instant) -> f64 {
        share(self.since, self.coming(), now)
    }

    /// How bright the light over them is, from 0 to 1.
    pub fn light(&self, now: Instant) -> f64 {
        1.0 - share(self.settles(), GLOWS, now)
    }

    pub fn is_over(&self, now: Instant) -> bool {
        now >= self.until()
    }

    /// When it looks different the next time, as in `Life::changes`.
    pub fn changes(&self, now: Instant) -> Option<Instant> {
        let is_lit = now < self.settles() + GLOWS;
        (!self.is_over(now)).then(|| if is_lit { now } else { self.until() })
    }

    /// How many of its letters have come.
    fn shown(&self, now: Instant) -> usize {
        self.known + (self.new_letters() as f64 * self.come(now)) as usize
    }

    fn new_letters(&self) -> usize {
        self.text.chars().count() - self.known
    }

    fn coming(&self) -> Duration {
        let most = match self.voice {
            Voice::Heard => 160,
            Voice::Said => 650,
            Voice::Typed => 450,
        };
        LETTER
            .saturating_mul(u32::try_from(self.new_letters()).unwrap_or(u32::MAX))
            .min(Duration::from_millis(most))
    }

    fn settles(&self) -> Instant {
        self.since + self.coming()
    }

    fn until(&self) -> Instant {
        let words = self.text.split_whitespace().count() as u32;
        let stays = match self.voice {
            Voice::Heard => WAITS,
            Voice::Said => (STAYS + WORD.saturating_mul(words)).min(LONGEST),
            Voice::Typed => SEEN,
        };
        self.settles() + stays
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn said(text: &str, since: Instant) -> Bubble {
        Bubble::new(text, Voice::Said, None, since)
    }

    #[test]
    fn its_letters_come_and_the_light_on_them_goes() {
        let start = Instant::now();
        let bubble = said("Found it. One result", start);
        // 20 letters take 280 ms.
        for (at, come) in [(0, 0.0), (140, 0.5), (280, 1.0), (5000, 1.0)] {
            assert!((bubble.come(start + ms(at)) - come).abs() < 1e-6, "at {at} ms");
        }
        for (at, light) in [(0, 1.0), (280, 1.0), (530, 0.5), (780, 0.0)] {
            assert!((bubble.light(start + ms(at)) - light).abs() < 1e-6, "at {at} ms");
        }
        // 2.5 seconds and four words later it goes.
        assert!(!bubble.is_over(start + ms(3419)) && bubble.is_over(start + ms(3420)));
    }

    #[test]
    fn nobody_waits_for_the_letters_of_a_long_one() {
        let start = Instant::now();
        let long = "é ".repeat(500);
        for (voice, last) in [(Voice::Heard, 160), (Voice::Said, 650), (Voice::Typed, 450)] {
            let bubble = Bubble::new(&long, voice, None, start);
            assert!(bubble.come(start + ms(last - 1)) < 1.0 && bubble.come(start + ms(last)) == 1.0);
        }
        let said = said(&long, start);
        assert!(
            !said.is_over(start + ms(12_600)) && said.is_over(start + ms(12_650)),
            "nor forever"
        );
    }

    #[test]
    fn what_is_heard_goes_on_where_it_was() {
        let start = Instant::now();
        let first = Bubble::new("open the", Voice::Heard, None, start);
        let more = Bubble::new("open the budget", Voice::Heard, Some(&first), start + ms(400));
        assert_eq!((more.known, more.up, more.since), (8, start, start + ms(400)));
        assert_eq!(more.come(start + ms(449)), 0.5, "only what is new comes in");
        let other = Bubble::new("opera", Voice::Heard, Some(&more), start + ms(800));
        assert_eq!(other.known, 3, "it was heard wrong");
        assert!(!more.is_over(start + ms(6000)), "who speaks may stop to think");
        assert!(more.is_over(start + ms(6500)));
    }

    #[test]
    fn letters_that_had_not_come_yet_still_do() {
        let start = Instant::now();
        let first = said("Opening it", start);
        let more = Bubble::new("Opening it now", Voice::Said, Some(&first), start + ms(70));
        assert_eq!(more.known, 5);
    }

    #[test]
    fn another_sentence_begins_anew() {
        let start = Instant::now();
        let first = said("Opening it", start);
        let other = Bubble::new("Opening the other", Voice::Said, Some(&first), start + ms(500));
        assert_eq!((other.known, other.up), (0, start + ms(500)));
    }

    #[test]
    fn another_voice_begins_anew() {
        let start = Instant::now();
        let heard = Bubble::new("open the budget", Voice::Heard, None, start);
        let said = Bubble::new("open", Voice::Said, Some(&heard), start + ms(500));
        assert_eq!((said.known, said.up), (0, start + ms(500)));
        let late = start + ms(60_000);
        let again = Bubble::new("open", Voice::Said, Some(&said), late);
        assert_eq!((again.known, again.up), (0, late), "the one before has gone");
    }

    #[test]
    fn it_tells_when_it_changes_next() {
        let start = Instant::now();
        let bubble = said("One two", start);
        // 98 ms to come, 500 ms of light, and 2820 ms to read it.
        for (at, next) in [(0, Some(0)), (597, Some(597)), (598, Some(2918)), (2918, None)] {
            assert_eq!(
                bubble.changes(start + ms(at)),
                next.map(|next| start + ms(next)),
                "at {at} ms"
            );
        }
    }
}
