//! What is said to who cannot see the companion.

use std::time::{Duration, Instant};

use crate::brand::NAME;
use crate::mood::{Mood, State};
use crate::question::Question;
use crate::scene::Scene;

/// Between two that can wait. The one between them is not said.
const APART: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub(crate) struct Announcer {
    mood: Option<Mood>,
    /// Which question it said, by when that came up.
    asked: Option<Instant>,
    said: Option<Instant>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Announcement {
    pub words: String,
    /// It does not wait for what is being said.
    pub is_urgent: bool,
}

impl Announcer {
    /// What of the scene is new since the last time.
    pub fn read(&mut self, scene: &Scene, now: Instant) -> Option<Announcement> {
        let state = scene.moods.at(now);
        let before = self.mood.replace(state.mood);
        let asks = scene.question.as_ref();
        let asked = std::mem::replace(&mut self.asked, asks.map(|question| question.since));
        let is_urgent = self.asked.is_some() && self.asked != asked;
        let words = match asks {
            Some(question) if is_urgent => about(question),
            // It waits for an answer, and that was said.
            Some(_) => return None,
            None => mood(&state),
        };
        let is_new = before.is_some_and(|before| before != state.mood);
        let is_soon = self.said.is_some_and(|said| now < said + APART);
        if !is_urgent && (!is_new || is_soon) {
            return None;
        }
        self.said = Some(now);
        Some(Announcement { words, is_urgent })
    }
}

fn mood(state: &State) -> String {
    match state.mood {
        Mood::Error => format!("{NAME}: {}", state.words),
        Mood::Idle => format!("{NAME} is idle"),
        _ => format!("{NAME} is {}", inside(&state.words)),
    }
}

/// What the buttons by the companion are for.
pub(crate) fn buttons(scene: &Scene, now: Instant) -> String {
    match &scene.question {
        Some(question) => about(question),
        None => format!("{NAME}, {}", scene.moods.at(now).words),
    }
}

fn about(question: &Question) -> String {
    format!("{NAME} wants to {}", inside(&question.about))
}

/// As it is written inside of a sentence.
fn inside(words: &str) -> String {
    let mut letters = words.chars();
    match letters.next() {
        Some(first) if !letters.clone().next().is_some_and(char::is_uppercase) => {
            first.to_lowercase().chain(letters).collect()
        }
        // An abbreviation.
        _ => words.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use freefall_protocol::Label;

    use super::*;
    use crate::choices::Choices;
    use crate::stage::Stage;

    #[test]
    fn it_says_what_changes_and_a_question_at_once() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let (mut stage, scene) = Stage::new(Choices::default(), start);
        let mut announcer = Announcer::default();
        let mut said = |ms: u64| {
            let said = announcer.read(&scene.borrow(), at(ms));
            said.map(|said| (said.words, said.is_urgent))
        };
        let calmly = |words: &str| Some((words.to_owned(), false));
        assert_eq!(said(0), None, "nothing has happened yet");

        stage.label(Label::Working, at(0));
        assert_eq!(said(0), calmly("Saeta is working"));
        assert_eq!(said(100), None, "once");
        stage.label(Label::Paused, at(200));
        assert_eq!(said(200), None, "too soon after the last one");

        stage.label(Label::Asking, at(300));
        stage.ask("Press Send", Duration::from_secs(5), at(300));
        let asked = Some(("Saeta wants to press Send".to_owned(), true));
        assert_eq!(said(300), asked, "also right after another");
        assert_eq!(said(2500), None, "nor that it waits, which is the same");

        let buttons = |ms: u64| super::buttons(&scene.borrow(), at(ms));
        assert_eq!(buttons(2500), "Saeta wants to press Send");

        stage.answered(true, at(3000));
        assert_eq!(buttons(3000), "Saeta, Working");
        stage.done(at(3000));
        assert_eq!(said(3000), calmly("Saeta is done"));
        stage.error("No connection to the brain", at(5000));
        assert_eq!(said(5000), calmly("Saeta: No connection to the brain"));
        stage.label(Label::Listening, at(5100));
        assert_eq!(said(9500), calmly("Saeta is idle"));
    }
}
