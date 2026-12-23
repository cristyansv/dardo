//! Words by the companion, whoever's they are: when their letters come, how
//! long the light on them lasts, and when they go.

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::keys::Keys;
use crate::life::share;
use crate::stay::Stay;
use crate::stress::read;

/// The new letters come one after another, and all of them soon.
const LETTER: Duration = Duration::from_millis(14);
/// Those of the user fade in together, and are read at once.
const FADES_IN: Duration = Duration::from_millis(180);
/// The light over the newest ones goes out after them.
const GLOWS: Duration = Duration::from_millis(500);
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
    /// About what went wrong.
    Warns,
    /// The agent's, for an app.
    Typed,
    /// The agent's, about what the user can do next, or what it waits for. What
    /// is in quotes in it is for them to say.
    Hints,
}

/// A part of a text that stands out.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Stressed {
    /// So many, from the first one of the text on.
    pub letters: Range<usize>,
    /// When the last of them has come.
    pub there: Instant,
}

/// Keys that a text names. One sees them in place of what they are called.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Named {
    /// The letters of that, from the first one of the text on.
    pub letters: Range<usize>,
    pub keys: Keys,
}

impl Named {
    /// `text`: what is before them, what they are called, and what is after it.
    pub fn new(text: [&str; 3], keys: Keys) -> Named {
        let [before, called, _] = text.map(|part| part.chars().count());
        Named {
            letters: before..before + called,
            keys,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bubble {
    /// Without the stars of the model.
    pub text: String,
    pub stressed: Vec<Stressed>,
    pub named: Option<Named>,
    pub voice: Voice,
    /// When it came up. Its words can be others since.
    pub up: Instant,
    /// Since when it has these words.
    pub since: Instant,
    /// How many of its letters were there before.
    pub known: usize,
    /// When all of the others have come.
    settles: Instant,
    stay: Stay,
}

impl Bubble {
    /// `before`: the one that is there now. Words go on from it when it has
    /// their beginning. Of what is heard, some of that can be other words now,
    /// and in a hint a number counts.
    pub fn new(text: &str, voice: Voice, before: Option<&Bubble>, now: Instant) -> Bubble {
        let (text, stressed) = match voice {
            Voice::Said => read(text),
            Voice::Warns => (read(text).0, Vec::new()),
            Voice::Heard | Voice::Typed | Voice::Hints => (text.to_owned(), Vec::new()),
        };
        let goes_on = |before: &&Bubble| {
            let is_same = matches!(voice, Voice::Heard | Voice::Hints) || text.starts_with(&before.text);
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
        let known = before.map_or(0, same);
        let new = text.chars().count() - known;
        let settles = now + coming(voice, new);
        let mut stay = match voice {
            Voice::Heard => Stay::of(WAITS, settles),
            Voice::Said | Voice::Warns => Stay::to_read(&text, settles),
            Voice::Typed => Stay::of(SEEN, settles),
            Voice::Hints => Stay::for_good(),
        };
        // The pointer has not left it.
        stay.point(before.is_some_and(|before| before.stay.is_held()), now);
        let old = before.map_or(&[][..], |before| &before.stressed);
        let comes = |letter: usize| {
            let share = letter.saturating_sub(known) as f64 / new.max(1) as f64;
            now + (settles - now).mul_f64(share.min(1.0))
        };
        let part = |letters: Range<usize>| {
            // One that was there grows, and does not come anew.
            let same = old.iter().find(|old| old.letters.start == letters.start);
            let there = same.map(|old| old.there).filter(|there| *there <= now);
            Stressed {
                there: there.unwrap_or_else(|| comes(letters.end)),
                letters,
            }
        };
        let stressed = kept(old, &stressed, known).into_iter().map(part).collect();
        Bubble {
            text,
            stressed,
            named: None,
            voice,
            up: before.map_or(now, |before| before.up),
            since: now,
            known,
            settles,
            stay,
        }
    }

    /// Whether the pointer is on it. It is there to be read, or it goes on by
    /// itself.
    pub fn point(&mut self, is_on: bool, now: Instant) {
        self.stay.point(is_on && self.is_to_read(), now);
    }

    pub fn is_to_read(&self) -> bool {
        matches!(self.voice, Voice::Said | Voice::Warns)
    }

    /// Whether these are its words, now perhaps with their signs: what was
    /// heard comes once more when all of it was understood.
    pub fn is_same(&self, text: &str) -> bool {
        let letters = |text: &str| -> String {
            let letters = text.chars().filter(|letter| letter.is_alphanumeric());
            letters.flat_map(char::to_lowercase).collect()
        };
        letters(&self.text) == letters(text)
    }

    /// How much of its new letters has come, from 0 to 1.
    pub fn come(&self, now: Instant) -> f64 {
        share(self.since, self.settles - self.since, now)
    }

    /// How bright the light over them is, from 0 to 1. The user's own have
    /// none.
    pub fn light(&self, now: Instant) -> f64 {
        match self.glows() {
            Duration::ZERO => 0.0,
            glows => 1.0 - share(self.settles, glows, now),
        }
    }

    pub fn is_over(&self, now: Instant) -> bool {
        self.stay.over(now).is_some()
    }

    /// When it looks different the next time, as in `Life::changes`.
    pub fn changes(&self, now: Instant) -> Option<Instant> {
        if self.is_over(now) {
            return None;
        }
        let is_moving = now < self.settles + self.glows();
        if is_moving { Some(now) } else { self.stay.until() }
    }

    /// How many of its letters have come. Of those that fade in none begins
    /// anew.
    fn shown(&self, now: Instant) -> usize {
        match self.voice {
            Voice::Heard => self.known + self.new_letters(),
            _ => self.known + (self.new_letters() as f64 * self.come(now)) as usize,
        }
    }

    fn new_letters(&self) -> usize {
        self.text.chars().count() - self.known
    }

    fn glows(&self) -> Duration {
        match self.voice {
            Voice::Heard => Duration::ZERO,
            // A number that counts would flicker.
            Voice::Hints if self.known > 0 => Duration::ZERO,
            _ => GLOWS,
        }
    }
}

/// A word stays as heavy as it came, or all that is after it would move.
fn kept(before: &[Stressed], stressed: &[Range<usize>], known: usize) -> Vec<Range<usize>> {
    let there = before
        .iter()
        .map(|part| &part.letters)
        .filter(|part| part.start < known);
    let grown = there.map(|part| stressed.iter().find(|new| new.start == part.start).unwrap_or(part));
    let new = stressed.iter().filter(|part| part.start >= known);
    grown.chain(new).cloned().collect()
}

/// How long so many letters take.
fn coming(voice: Voice, letters: usize) -> Duration {
    let most = match voice {
        Voice::Heard => return FADES_IN,
        Voice::Said | Voice::Warns | Voice::Hints => 650,
        Voice::Typed => 450,
    };
    LETTER
        .saturating_mul(u32::try_from(letters).unwrap_or(u32::MAX))
        .min(Duration::from_millis(most))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::underline::GROWS;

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
        // 3 seconds and 20 letters later it goes.
        assert!(!bubble.is_over(start + ms(4479)) && bubble.is_over(start + ms(4480)));
    }

    #[test]
    fn what_the_user_says_has_no_light() {
        let start = Instant::now();
        let heard = Bubble::new("open the budget", Voice::Heard, None, start);
        for at in [0, 80, 160, 300] {
            assert_eq!(heard.light(start + ms(at)), 0.0, "at {at} ms");
        }
        assert_eq!(heard.changes(start + ms(179)), Some(start + ms(179)));
        assert_eq!(
            heard.changes(start + ms(180)),
            Some(start + ms(6180)),
            "it stands still"
        );
    }

    #[test]
    fn what_is_to_be_read_waits_while_the_pointer_is_on_it() {
        let start = Instant::now();
        for (voice, waits) in [
            (Voice::Said, true),
            (Voice::Warns, true),
            (Voice::Heard, false),
            (Voice::Typed, false),
        ] {
            let mut bubble = Bubble::new("Opening it", voice, None, start);
            bubble.point(true, start + ms(1000));
            assert_eq!(!bubble.is_over(start + ms(60_000)), waits, "{voice:?}");
            if waits {
                assert_eq!(bubble.changes(start + ms(1000)), None, "nothing moves");
                let more = Bubble::new("Opening it now", voice, Some(&bubble), start + ms(2000));
                assert!(!more.is_over(start + ms(60_000)), "the pointer is still there");
            }
            bubble.point(false, start + ms(60_000));
            assert!(bubble.is_over(start + ms(63_000)));
            assert_eq!(bubble.is_over(start + ms(62_999)), !waits);
        }
    }

    #[test]
    fn what_to_do_next_does_not_go_by_itself() {
        let start = Instant::now();
        let mut hint = Bubble::new("Say “open Notes”", Voice::Hints, None, start);
        // 16 letters take 224 ms, and the light on them 500 more.
        assert_eq!(hint.come(start + ms(112)), 0.5, "it comes as what is said");
        assert_eq!(hint.changes(start + ms(723)), Some(start + ms(723)));
        for is_on in [true, false] {
            hint.point(is_on, start + ms(800));
            assert_eq!(hint.changes(start + ms(800)), None, "nothing moves");
            assert!(!hint.is_over(start + ms(86_400_000)));
        }
    }

    #[test]
    fn a_number_counts_without_a_new_light() {
        let start = Instant::now();
        let hint =
            |text: &str, before: Option<&Bubble>, at: u64| Bubble::new(text, Voice::Hints, before, start + ms(at));
        let first = hint("Loading, 9%", None, 0);
        assert_eq!(first.light(start + ms(100)), 1.0);
        let next = hint("Loading, 10%", Some(&first), 1000);
        assert_eq!((next.up, next.known), (start, 9));
        // 3 letters take 42 ms.
        assert_eq!((next.come(start + ms(1021)), next.light(start + ms(1021))), (0.5, 0.0));
        assert_eq!(
            next.changes(start + ms(1042)),
            None,
            "it stands still until the next one"
        );
        let other = hint("No internet.", Some(&next), 2000);
        assert_eq!((other.known, other.light(start + ms(2000))), (0, 1.0), "that is news");
    }

    #[test]
    fn nobody_waits_for_the_letters_of_a_long_one() {
        let start = Instant::now();
        let long = "é ".repeat(500);
        for (voice, last) in [
            (Voice::Heard, 180),
            (Voice::Said, 650),
            (Voice::Warns, 650),
            (Voice::Typed, 450),
        ] {
            let bubble = Bubble::new(&long, voice, None, start);
            assert!(bubble.come(start + ms(last - 1)) < 1.0 && bubble.come(start + ms(last)) == 1.0);
        }
    }

    #[test]
    fn it_knows_its_words_without_their_signs() {
        let heard = Bubble::new("open the budget", Voice::Heard, None, Instant::now());
        assert!(heard.is_same("Open the budget.") && heard.is_same("open the budget"));
        assert!(!heard.is_same("Open the budgets") && !heard.is_same("Open"));
    }

    #[test]
    fn what_is_heard_goes_on_where_it_was() {
        let start = Instant::now();
        let first = Bubble::new("open the", Voice::Heard, None, start);
        let more = Bubble::new("open the budget", Voice::Heard, Some(&first), start + ms(400));
        assert_eq!((more.known, more.up, more.since), (8, start, start + ms(400)));
        assert_eq!(more.come(start + ms(490)), 0.5, "only what is new comes in");
        let other = Bubble::new("opera", Voice::Heard, Some(&more), start + ms(800));
        assert_eq!(other.known, 3, "it was heard wrong");
        assert!(!more.is_over(start + ms(6000)), "who speaks may stop to think");
        assert!(more.is_over(start + ms(6600)));
    }

    #[test]
    fn letters_that_had_not_come_yet_still_do() {
        let start = Instant::now();
        let first = said("Opening it", start);
        let more = Bubble::new("Opening it now", Voice::Said, Some(&first), start + ms(70));
        assert_eq!(more.known, 5);
    }

    #[test]
    fn the_words_of_the_user_fade_in_together() {
        let start = Instant::now();
        let first = Bubble::new("Send", Voice::Heard, None, start);
        assert_eq!((first.come(start + ms(90)), first.come(start + ms(180))), (0.5, 1.0));
        let more = Bubble::new("Send it to Ana", Voice::Heard, Some(&first), start + ms(40));
        assert_eq!(more.known, 4, "one that is still coming does not begin again");
        assert_eq!(more.come(start + ms(220)), 1.0);
    }

    #[test]
    fn a_word_that_is_there_stays_as_heavy_as_it_came() {
        let start = Instant::now();
        let mut last: Option<Bubble> = None;
        let mut say = |text: &str, ms: u64| -> (usize, Vec<(usize, usize)>) {
            let bubble = Bubble::new(text, Voice::Said, last.as_ref(), start + Duration::from_millis(ms));
            let letters = bubble.stressed.iter().map(|part| &part.letters);
            let stressed = letters.map(|part| (part.start, part.end)).collect();
            let known = bubble.known;
            last = Some(bubble);
            (known, stressed)
        };
        assert_eq!(say("At **fo", 0), (0, vec![(3, 5)]));
        assert_eq!(say("At **four**, wi", 1000), (5, vec![(3, 7)]), "it grows");
        assert_eq!(say("At **four**, with *", 2000), (11, vec![(3, 7)]));
        assert_eq!(say("**Done**", 3000), (0, vec![(0, 4)]));
        assert_eq!(say("Done. I sent it to **Ana**.", 4000), (4, vec![(0, 4), (19, 22)]));
        assert_eq!(say("Yes", 5000), (0, vec![]));
        assert_eq!(say("**Yes**, it is", 6000), (3, vec![]), "it does not become it");
    }

    #[test]
    fn it_knows_when_what_stands_out_is_there() {
        let start = Instant::now();
        let there = |bubble: &Bubble| -> Vec<f64> {
            let parts = bubble.stressed.iter();
            let passed = parts.map(|part| (part.there - start).as_secs_f64() * 1000.0);
            passed.map(f64::round).collect()
        };
        // Each letter takes 14 ms. The last one of "four" is the 13th.
        let one = said("It is at **four**. Bring **it", start);
        assert_eq!(there(&one), [182.0, 322.0]);
        let more = |text: &str, before: &Bubble, at: u64| Bubble::new(text, Voice::Said, Some(before), start + ms(at));
        let grows = more("It is at **four**. Bring **it to Ana", &one, 200);
        assert_eq!((grows.known, there(&grows)), (14, vec![182.0, 200.0 + 16.0 * 14.0]));
        let longer = more("It is at **four**. Bring **it to Ana and Bo**.", &grows, 1000);
        assert_eq!(longer.stressed[1].letters, 21..37);
        assert_eq!(there(&longer), there(&grows), "what is there does not come anew");
        // All that comes after it is over before the light on its letters is.
        for bubble in [&one, &grows, &longer] {
            let last = bubble.stressed.iter().map(|part| part.there + GROWS).max();
            assert!(last.is_some_and(|last| bubble.changes(last) == Some(last)));
        }
    }

    #[test]
    fn only_what_the_agent_says_stands_out() {
        for (voice, text, count) in [
            (Voice::Said, "It is here", 1),
            (Voice::Warns, "It is here", 0),
            (Voice::Heard, "It is **here**", 0),
            (Voice::Typed, "It is **here**", 0),
        ] {
            let bubble = Bubble::new("It is **here**", voice, None, Instant::now());
            assert_eq!((&*bubble.text, bubble.stressed.len()), (text, count), "{voice:?}");
        }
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
        // 98 ms to come, 500 ms of light, and 3420 ms to read it.
        for (at, next) in [(0, Some(0)), (597, Some(597)), (598, Some(3518)), (3518, None)] {
            assert_eq!(
                bubble.changes(start + ms(at)),
                next.map(|next| start + ms(next)),
                "at {at} ms"
            );
        }
    }
}
