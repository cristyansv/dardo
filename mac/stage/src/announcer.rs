//! What is said to who cannot see the companion.

use std::time::{Duration, Instant};

use crate::brand::NAME;
use crate::bubble::Bubble;
use crate::mood::{Mood, State};
use crate::question::Question;
use crate::scene::Scene;

/// Between two that can wait. The one between them is not said.
const APART: Duration = Duration::from_millis(1500);
/// More of an answer can come after a moment. It is said once none has for so
/// long.
const QUIET: Duration = Duration::from_millis(600);

#[derive(Default)]
pub(crate) struct Announcer {
    mood: Option<Mood>,
    /// Of what it wants to do, by when that came up, it said this one.
    told: Option<Instant>,
    /// So many letters of the answer that came up then have been said.
    answered: Option<(Instant, usize)>,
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
        let wants = wants(scene);
        let told = std::mem::replace(&mut self.told, wants.as_ref().map(|(since, _)| *since));
        let is_urgent = self.told.is_some() && self.told != told;
        let is_new = before.is_some_and(|before| before != state.mood);
        let is_soon = self.said.is_some_and(|said| now < said + APART);
        let words = match wants {
            Some((_, words)) if is_urgent => words,
            // It waits, and that was said.
            Some(_) => return None,
            None => match self.answer(scene, now) {
                Some(words) => words,
                None if is_new && !is_soon => mood(&state),
                None => return None,
            },
        };
        self.said = Some(now);
        Some(Announcement { words, is_urgent })
    }

    /// When it has something to say although nothing happens until then.
    pub fn changes(&self, scene: &Scene, now: Instant) -> Option<Instant> {
        self.unsaid(scene, now).map(|(answer, _)| answer.since + QUIET)
    }

    /// What of an answer is new, once no more of it comes.
    fn answer(&mut self, scene: &Scene, now: Instant) -> Option<String> {
        let (answer, said) = self.unsaid(scene, now)?;
        if now < answer.since + QUIET {
            return None;
        }
        self.answered = Some((answer.up, answer.text.chars().count()));
        let new: String = answer.text.chars().skip(said).filter(|sign| *sign != '`').collect();
        Some(new.trim().to_owned())
    }

    /// An answer that has not been said to its end, and how much of it has
    /// been. `None`: also when the app reads it aloud itself.
    fn unsaid<'a>(&self, scene: &'a Scene, now: Instant) -> Option<(&'a Bubble, usize)> {
        let answer = scene
            .speech(now)
            .filter(|bubble| bubble.is_to_read() && !scene.choices.speaks)?;
        let said = self.answered.filter(|(up, _)| *up == answer.up);
        let said = said.map_or(0, |(_, letters)| letters);
        (said < answer.text.chars().count()).then_some((answer, said))
    }
}

/// What it wants to do, and when that came up.
fn wants(scene: &Scene) -> Option<(Instant, String)> {
    let asks = scene.question.as_ref();
    let asks = asks.map(|question| (question.wait.since, about(question)));
    asks.or_else(|| {
        let notice = scene.notice.as_ref()?;
        Some((notice.wait.since, format!("{NAME}: {}. {}", notice.about, notice.stops)))
    })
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
    fn it_says_what_changes_and_what_it_wants_at_once() {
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
        assert_eq!(said(0), calmly("Dardo is working"));
        assert_eq!(said(100), None, "once");
        stage.label(Label::Paused, at(200));
        assert_eq!(said(200), None, "too soon after the last one");

        stage.label(Label::Asking, at(300));
        stage.ask("Press Send", Duration::from_secs(5), at(300));
        let asked = Some(("Dardo wants to press Send".to_owned(), true));
        assert_eq!(said(300), asked, "also right after another");
        assert_eq!(said(2500), None, "nor that it waits, which is the same");

        let buttons = |ms: u64| super::buttons(&scene.borrow(), at(ms));
        assert_eq!(buttons(2500), "Dardo wants to press Send");

        stage.answered(true, at(3000));
        assert_eq!(buttons(3000), "Dardo, Working");
        stage.done(at(3000));
        assert_eq!(said(3000), calmly("Dardo is done"));
        stage.error("No connection to the brain", at(5000));
        assert_eq!(said(5000), calmly("Dardo: No connection to the brain"));
        stage.label(Label::Listening, at(5100));
        assert_eq!(said(9600), calmly("Dardo is idle"));

        stage.notice(
            "Send “Hi” to Ana",
            "Say “cancel” to stop",
            Duration::from_secs(3),
            at(9700),
        );
        let told = Some(("Dardo: Send “Hi” to Ana. Say “cancel” to stop".to_owned(), true));
        assert_eq!(said(9700), told, "with how to stop it");
        assert_eq!(said(20_000), None, "once");
    }

    #[test]
    fn it_says_an_answer_once_and_not_piece_by_piece() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let (mut stage, scene) = Stage::new(Choices::default(), start);
        let mut announcer = Announcer::default();
        // What it says then, and when it has something to say by itself.
        let mut said = |ms: u64| {
            let said = announcer.read(&scene.borrow(), at(ms));
            let next = announcer.changes(&scene.borrow(), at(ms));
            (said.map(|said| (said.words, said.is_urgent)), next)
        };
        let calmly = |words: &str| (Some((words.to_owned(), false)), None);
        assert_eq!(said(0), (None, None));

        stage.transcript("When is it?", at(0));
        assert_eq!(said(700), (None, None), "these are the user's own words");
        stage.say("It is at", at(1000));
        assert_eq!(said(1000), (None, Some(at(1600))), "it goes on");
        stage.say("It is at **four**, in `Room 2`.", at(1500));
        assert_eq!(said(1600), (None, Some(at(2100))));
        assert_eq!(said(2100), calmly("It is at four, in Room 2."));
        assert_eq!(said(2600), (None, None), "once");
        stage.say("It is at **four**, in `Room 2`. With Ana.", at(2700));
        assert_eq!(said(3300), calmly("With Ana."));

        stage.transcript("And after that?", at(4000));
        stage.say("It is at", at(5000));
        assert_eq!(said(5600), calmly("It is at"), "that is another answer");

        stage.choose(Choices {
            speaks: true,
            ..Choices::default()
        });
        stage.say("It is at five.", at(6000));
        assert_eq!(said(6600), (None, None), "the app says it itself");
    }
}
