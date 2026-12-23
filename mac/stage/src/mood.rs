//! What the companion is doing, which its light tells, and VoiceOver in a word.

use std::time::{Duration, Instant};

use freefall_protocol::Label;

use crate::stay::Stay;

/// How long it shows that something is done.
const DONE: Duration = Duration::from_secs(4);
/// What is over sooner needs no button that stops it.
const SOON: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mood {
    Idle,
    /// They may speak in a moment: the microphone does not hear them yet.
    Waking,
    Listening,
    Thinking,
    Working,
    Asking,
    Paused,
    Error,
    Done,
}

/// Since when it is in a mood, and why.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct State {
    /// Empty: none.
    pub words: String,
    pub mood: Mood,
    pub since: Instant,
}

/// What it is doing, and for a while what just happened.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Moods {
    steady: State,
    brief: Option<(State, Stay)>,
    /// Since when it has something to do. `None`: it has nothing.
    busy: Option<Instant>,
    /// Whether an open microphone hears by now.
    hears: bool,
}

impl State {
    fn new(mood: Mood, words: &str, since: Instant) -> State {
        State {
            words: words.to_owned(),
            mood,
            since,
        }
    }
}

impl Moods {
    pub fn new(now: Instant) -> Moods {
        Moods {
            steady: State::new(Mood::Idle, "", now),
            brief: None,
            busy: None,
            hears: true,
        }
    }

    pub fn at(&self, now: Instant) -> State {
        let Some((brief, stay)) = &self.brief else {
            return self.steady.clone();
        };
        match stay.over(now) {
            None => brief.clone(),
            Some(over) => State {
                since: self.steady.since.max(over),
                ..self.steady.clone()
            },
        }
    }

    /// When it changes by itself. `None`: it does not.
    pub fn changes(&self, now: Instant) -> Option<Instant> {
        let (_, stay) = self.brief.as_ref()?;
        stay.until().filter(|until| now < *until)
    }

    /// Whether the pointer is on the words that came up then.
    pub fn point(&mut self, words: Option<Instant>, now: Instant) {
        if let Some((brief, stay)) = &mut self.brief {
            stay.point(words == Some(brief.since), now);
        }
    }

    /// What just happened does not matter any more.
    pub fn forget(&mut self) {
        self.brief = None;
    }

    /// Whether an open microphone hears by now.
    pub fn hears(&mut self, hears: bool, now: Instant) {
        self.hears = hears;
        if matches!(self.steady.mood, Mood::Waking | Mood::Listening) {
            self.label(Label::Listening, true, now);
        }
    }

    /// The brain rests as "Listening" whether or not anybody hears. That
    /// word shows only while the microphone does.
    pub fn label(&mut self, label: Label, microphone: bool, now: Instant) {
        let (mood, words) = match label {
            // After a stop they can say what to do instead.
            Label::Listening | Label::Paused if microphone && self.hears => (Mood::Listening, "Listening"),
            Label::Listening | Label::Paused if microphone => (Mood::Waking, ""),
            // The brain rests right after an error, and that does not take
            // the error away.
            Label::Listening => (Mood::Idle, ""),
            Label::Thinking => (Mood::Thinking, label.as_str()),
            Label::Working => (Mood::Working, label.as_str()),
            Label::Asking => (Mood::Asking, label.as_str()),
            Label::Paused => (Mood::Paused, label.as_str()),
        };
        let is_brief = self.brief.as_ref().is_some_and(|(_, stay)| stay.over(now).is_none());
        // It rests like that too while the user can speak at any time.
        let rests = matches!(mood, Mood::Idle | Mood::Waking | Mood::Listening);
        let interrupts = !rests && is_brief;
        if interrupts {
            self.forget();
        }
        if interrupts || mood != self.steady.mood {
            self.steady = State::new(mood, words, now);
        }
        self.busy = self.busy.or(Some(now)).filter(|_| !rests);
    }

    /// From when on the user can stop it. `None`: there is nothing to stop.
    pub fn stops(&self) -> Option<Instant> {
        self.busy.map(|since| since + SOON)
    }

    pub fn error(&mut self, words: &str, now: Instant) {
        let error = State::new(Mood::Error, words, now);
        self.brief = Some((error, Stay::to_read(words, now)));
    }

    pub fn done(&mut self, now: Instant) {
        if self.at(now).mood != Mood::Error {
            let done = State::new(Mood::Done, "Done", now);
            self.brief = Some((done, Stay::of(DONE, now)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(moods: &Moods, now: Instant) -> (Mood, String) {
        let state = moods.at(now);
        (state.mood, state.words)
    }

    #[test]
    fn it_says_what_the_agent_does() {
        let now = Instant::now();
        for (label, microphone, mood, words) in [
            (Label::Listening, true, Mood::Listening, "Listening"),
            (Label::Listening, false, Mood::Idle, ""),
            (Label::Thinking, false, Mood::Thinking, "Thinking"),
            (Label::Working, true, Mood::Working, "Working"),
            (Label::Asking, false, Mood::Asking, "Waiting for you"),
            (Label::Paused, false, Mood::Paused, "Paused"),
            (Label::Paused, true, Mood::Listening, "Listening"),
        ] {
            let mut moods = Moods::new(now);
            moods.label(label, microphone, now);
            assert_eq!(seen(&moods, now), (mood, words.to_owned()));
            assert_eq!(moods.changes(now), None);
        }
    }

    /// A headset takes a moment each time that it is called.
    #[test]
    fn it_listens_only_once_it_hears() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut moods = Moods::new(start);
        moods.hears(false, start);
        assert_eq!(moods.at(start).mood, Mood::Idle, "nobody wants to speak");
        moods.label(Label::Listening, true, at(1));
        assert_eq!(seen(&moods, at(1)), (Mood::Waking, String::new()));
        assert_eq!(moods.stops(), None);
        moods.hears(true, at(800));
        assert_eq!(seen(&moods, at(800)), (Mood::Listening, "Listening".to_owned()));
        moods.hears(false, at(900));
        assert_eq!(moods.at(at(900)).mood, Mood::Waking, "it is called once more");
        moods.label(Label::Working, true, at(1000));
        for hears in [true, false] {
            moods.hears(hears, at(1100));
            assert_eq!(moods.at(at(1100)).mood, Mood::Working, "what it does goes on");
        }
        moods.label(Label::Paused, true, at(1200));
        assert_eq!(moods.at(at(1200)).mood, Mood::Waking);
    }

    #[test]
    fn an_error_shows_for_as_long_as_it_takes_to_read_it() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut moods = Moods::new(start);
        moods.label(Label::Working, false, start);
        moods.error("Took too long, so I stopped", at(100));
        // The brain rests right after it, and that does not take it away.
        moods.label(Label::Listening, false, at(101));
        // 3 seconds, and 27 letters.
        assert_eq!(
            seen(&moods, at(4719)),
            (Mood::Error, "Took too long, so I stopped".to_owned())
        );
        assert_eq!(moods.changes(at(200)), Some(at(4720)));
        assert_eq!(seen(&moods, at(4720)), (Mood::Idle, String::new()));
        assert_eq!(moods.at(at(9000)).since, at(4720), "it breathes from then on");
        assert_eq!(moods.changes(at(4720)), None);
    }

    #[test]
    fn an_error_waits_while_the_pointer_is_on_its_words() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut moods = Moods::new(start);
        moods.error("No", at(100));
        moods.point(Some(at(100)), at(1000));
        assert_eq!(
            (moods.at(at(60_000)).mood, moods.changes(at(1000))),
            (Mood::Error, None)
        );
        moods.point(None, at(60_000));
        assert_eq!(moods.changes(at(60_000)), Some(at(63_000)));
        moods.point(Some(at(5)), at(60_001));
        assert_eq!(moods.changes(at(60_001)), Some(at(63_000)), "that is about others");
        moods.point(Some(at(100)), at(60_002));
        moods.label(Label::Working, false, at(61_000));
        assert_eq!(moods.at(at(61_000)).mood, Mood::Working, "work does not wait for it");
        moods.error("No", at(62_000));
        moods.forget();
        assert_eq!(moods.at(at(62_000)).mood, Mood::Working);
    }

    #[test]
    fn work_and_a_pause_do_not_wait_for_what_was() {
        let now = Instant::now();
        for (label, mood) in [
            (Label::Thinking, Mood::Thinking),
            (Label::Working, Mood::Working),
            (Label::Asking, Mood::Asking),
            (Label::Paused, Mood::Paused),
        ] {
            let mut moods = Moods::new(now);
            moods.error("No", now);
            moods.label(label, false, now);
            assert_eq!(moods.at(now).mood, mood);
        }
        let mut moods = Moods::new(now);
        moods.error("No", now);
        moods.label(Label::Listening, true, now);
        assert_eq!(moods.at(now).mood, Mood::Error, "it only rests");
        moods.forget();
        assert_eq!(moods.at(now).mood, Mood::Listening);
    }

    #[test]
    fn only_what_takes_a_while_can_be_stopped() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut moods = Moods::new(start);
        moods.label(Label::Listening, true, start);
        assert_eq!(moods.stops(), None, "it only hears");
        for (label, ms) in [(Label::Thinking, 100), (Label::Working, 300), (Label::Paused, 700)] {
            moods.label(label, false, at(ms));
            assert_eq!(moods.stops(), Some(at(900)), "since it began");
        }
        moods.label(Label::Listening, false, at(1000));
        assert_eq!(moods.stops(), None);
    }

    #[test]
    fn done_is_not_said_over_an_error() {
        let start = Instant::now();
        let late = start + Duration::from_secs(5);
        let mut moods = Moods::new(start);
        moods.error("No", start);
        moods.done(start);
        assert_eq!(moods.at(start).mood, Mood::Error);
        moods.done(late);
        assert_eq!(seen(&moods, late), (Mood::Done, "Done".to_owned()));
    }

    #[test]
    fn the_same_again_is_nothing_new() {
        let start = Instant::now();
        let late = start + Duration::from_secs(5);
        let mut moods = Moods::new(start);
        moods.label(Label::Working, false, start);
        moods.label(Label::Working, false, late);
        assert_eq!(moods.at(late).since, start);
    }
}
