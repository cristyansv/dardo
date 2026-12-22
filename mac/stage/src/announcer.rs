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
            // It says more than the mood that comes with it.
            None => match self.unsaid(scene, now) {
                Some(answer) => self.answer(answer, now)?,
                None if is_new && !is_soon => mood(&state),
                None => return None,
            },
        };
        self.said = Some(now);
        Some(Announcement { words, is_urgent })
    }

    /// When it has something to say although nothing happens until then.
    pub fn changes(&self, scene: &Scene, now: Instant) -> Option<Instant> {
        // An answer waits for what the user says to a question.
        let answer = self.unsaid(scene, now).filter(|_| scene.wait().is_none());
        answer.map(|(answer, _)| answer.since + QUIET)
    }

    /// What of an answer is new, once no more of it comes.
    fn answer(&mut self, (answer, said): (&Bubble, usize), now: Instant) -> Option<String> {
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
    use tokio::sync::watch;

    use super::*;
    use crate::choices::Choices;
    use crate::stage::Stage;

    struct World {
        stage: Stage,
        scene: watch::Receiver<Scene>,
        announcer: Announcer,
        start: Instant,
    }

    impl World {
        fn new() -> World {
            let start = Instant::now();
            let (stage, scene) = Stage::new(Choices::default(), start);
            let mut world = World {
                stage,
                scene,
                announcer: Announcer::default(),
                start,
            };
            assert_eq!(world.said(0), None, "nothing has happened yet");
            world
        }

        fn at(&self, ms: u64) -> Instant {
            self.start + Duration::from_millis(ms)
        }

        /// What it says then, and whether that is urgent.
        fn said(&mut self, ms: u64) -> Option<(String, bool)> {
            let now = self.at(ms);
            let said = self.announcer.read(&self.scene.borrow(), now);
            said.map(|said| (said.words, said.is_urgent))
        }

        /// When it says something by itself.
        fn next(&self, ms: u64) -> Option<Instant> {
            self.announcer.changes(&self.scene.borrow(), self.at(ms))
        }
    }

    fn calmly(words: &str) -> Option<(String, bool)> {
        Some((words.to_owned(), false))
    }

    fn at_once(words: &str) -> Option<(String, bool)> {
        Some((words.to_owned(), true))
    }

    #[test]
    fn it_says_what_changes_and_what_it_wants_at_once() {
        let mut world = World::new();
        world.stage.label(Label::Working, world.at(0));
        assert_eq!(world.said(0), calmly("Dardo is working"));
        assert_eq!(world.said(100), None, "once");
        world.stage.label(Label::Paused, world.at(200));
        assert_eq!(world.said(200), None, "too soon after the last one");

        world.stage.label(Label::Asking, world.at(300));
        world.stage.ask("Press Send", Duration::from_secs(5), world.at(300));
        let asked = at_once("Dardo wants to press Send");
        assert_eq!(world.said(300), asked, "also right after another");
        assert_eq!(world.said(2500), None, "nor that it waits, which is the same");

        let buttons = |world: &World, ms: u64| super::buttons(&world.scene.borrow(), world.at(ms));
        assert_eq!(buttons(&world, 2500), "Dardo wants to press Send");

        world.stage.answered(true, world.at(3000));
        assert_eq!(buttons(&world, 3000), "Dardo, Working");
        world.stage.done(world.at(3000));
        assert_eq!(world.said(3000), calmly("Dardo is done"));
        world.stage.error("No connection to the brain", world.at(5000));
        assert_eq!(world.said(5000), calmly("Dardo: No connection to the brain"));
        world.stage.label(Label::Listening, world.at(5100));
        assert_eq!(world.said(9600), calmly("Dardo is idle"));

        let (about, stops) = ("Send “Hi” to Ana", "Say “cancel” to stop");
        world.stage.notice(about, stops, Duration::from_secs(3), world.at(9700));
        let told = at_once("Dardo: Send “Hi” to Ana. Say “cancel” to stop");
        assert_eq!(world.said(9700), told, "with how to stop it");
        assert_eq!(world.said(20_000), None, "once");
    }

    #[test]
    fn it_says_an_answer_once_and_not_piece_by_piece() {
        let mut world = World::new();
        world.stage.transcript("When is it?", world.at(0));
        assert_eq!(world.said(700), None, "these are the user's own words");
        world.stage.say("It is at", world.at(1000));
        assert_eq!(world.said(1000), None, "it goes on");
        world.stage.say("It is at **four**, in `Room 2`.", world.at(1500));
        assert_eq!(world.said(1600), None);
        assert_eq!(world.next(1600), Some(world.at(2100)));
        assert_eq!(world.said(2100), calmly("It is at four, in Room 2."));
        assert_eq!(world.next(2100), None, "once");
        world
            .stage
            .say("It is at **four**, in `Room 2`. With Ana.", world.at(2700));
        assert_eq!(world.said(3300), calmly("With Ana."));

        world.stage.transcript("And after that?", world.at(4000));
        world.stage.say("It is at", world.at(5000));
        assert_eq!(world.said(5600), calmly("It is at"), "that is another answer");

        world.stage.choose(Choices {
            speaks: true,
            ..Choices::default()
        });
        world.stage.say("It is at five.", world.at(6000));
        assert_eq!(world.said(6600), None, "the app says it itself");
    }

    #[test]
    fn a_question_comes_before_an_answer() {
        let mut world = World::new();
        world.stage.say("It is at four.", world.at(0));
        world
            .stage
            .ask("Send it to Ana", Duration::from_secs(60), world.at(100));
        assert_eq!(world.said(100), at_once("Dardo wants to send it to Ana"));
        assert_eq!(world.said(900), None);
        assert_eq!(world.next(900), None, "nothing happens until they answer");
        world.stage.answered(true, world.at(1000));
        assert_eq!(world.said(1000), calmly("It is at four."));
    }

    #[test]
    fn an_answer_says_more_than_a_mood() {
        let mut world = World::new();
        let all = "The model took too long, so I stopped. Say it once more.";
        world.stage.error("Took too long, so I stopped", world.at(100));
        world.stage.say(all, world.at(100));
        assert_eq!(world.said(100), None, "that is in it too");
        assert_eq!(world.said(700), calmly(all));
    }
}
