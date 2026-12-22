//! What the companion is doing, which its light tells, and VoiceOver in a word.

use std::time::{Duration, Instant};

use freefall_protocol::Label;

/// How long an error, or that something is done, shows.
const BRIEF: Duration = Duration::from_secs(4);
/// What is over sooner needs no button that stops it.
const SOON: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mood {
    Idle,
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
    brief: Option<State>,
    /// Since when it has something to do. `None`: it has nothing.
    busy: Option<Instant>,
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
        }
    }

    pub fn at(&self, now: Instant) -> State {
        match (&self.brief, self.changes(now)) {
            (Some(brief), Some(_)) => brief.clone(),
            (Some(brief), None) => State {
                since: self.steady.since.max(brief.since + BRIEF),
                ..self.steady.clone()
            },
            (None, _) => self.steady.clone(),
        }
    }

    /// When it changes by itself. `None`: it does not.
    pub fn changes(&self, now: Instant) -> Option<Instant> {
        let until = self.brief.as_ref()?.since + BRIEF;
        (now < until).then_some(until)
    }

    /// The brain rests as "Listening" whether or not anybody hears. That
    /// word shows only while the microphone is open.
    pub fn label(&mut self, label: Label, microphone: bool, now: Instant) {
        let (mood, words) = match label {
            // The brain rests right after an error, and that does not take
            // the error away.
            Label::Listening if !microphone => (Mood::Idle, ""),
            Label::Listening => (Mood::Listening, label.as_str()),
            Label::Thinking => (Mood::Thinking, label.as_str()),
            Label::Working => (Mood::Working, label.as_str()),
            Label::Asking => (Mood::Asking, label.as_str()),
            Label::Paused => (Mood::Paused, label.as_str()),
        };
        let interrupts = mood != Mood::Idle && self.changes(now).is_some();
        if interrupts {
            self.brief = None;
        }
        if interrupts || mood != self.steady.mood {
            self.steady = State::new(mood, words, now);
        }
        let is_busy = !matches!(mood, Mood::Idle | Mood::Listening);
        self.busy = self.busy.or(Some(now)).filter(|_| is_busy);
    }

    /// From when on the user can stop it. `None`: there is nothing to stop.
    pub fn stops(&self) -> Option<Instant> {
        self.busy.map(|since| since + SOON)
    }

    pub fn error(&mut self, words: &str, now: Instant) {
        self.brief = Some(State::new(Mood::Error, words, now));
    }

    pub fn done(&mut self, now: Instant) {
        if self.at(now).mood != Mood::Error {
            self.brief = Some(State::new(Mood::Done, "Done", now));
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
        ] {
            let mut moods = Moods::new(now);
            moods.label(label, microphone, now);
            assert_eq!(seen(&moods, now), (mood, words.to_owned()));
            assert_eq!(moods.changes(now), None);
        }
    }

    #[test]
    fn an_error_shows_for_a_while() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut moods = Moods::new(start);
        moods.label(Label::Working, false, start);
        moods.error("Took too long, so I stopped", at(100));
        // The brain rests right after it, and that does not take it away.
        moods.label(Label::Listening, false, at(101));
        assert_eq!(
            seen(&moods, at(4099)),
            (Mood::Error, "Took too long, so I stopped".to_owned())
        );
        assert_eq!(moods.changes(at(200)), Some(at(4100)));
        assert_eq!(seen(&moods, at(4100)), (Mood::Idle, String::new()));
        assert_eq!(moods.at(at(9000)).since, at(4100), "it breathes from then on");
        assert_eq!(moods.changes(at(4100)), None);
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
        assert_eq!(moods.at(now).mood, Mood::Listening, "the user speaks again");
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
