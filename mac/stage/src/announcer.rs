//! What is said to who cannot see the companion.

use std::time::{Duration, Instant};

use crate::answer::plain;
use crate::brand::NAME;
use crate::life::earliest;
use crate::list::{List, Part};
use crate::mood::{Mood, State};
use crate::question::Question;
use crate::scene::Scene;

/// Between two that can wait. The one between them is not said.
const APART: Duration = Duration::from_millis(1500);
/// More of what is in the pill can come after a moment. It is said once none
/// has for so long.
const QUIET: Duration = Duration::from_millis(600);

#[derive(Default)]
pub(crate) struct Announcer {
    mood: Option<Mood>,
    /// Of what it wants to do, by when that came up, it said this one.
    told: Option<Instant>,
    /// Of the answer in the pill, and of the one on a card.
    heard: [Heard; 2],
    /// The list, as it was when it was said last.
    listed: Option<Listed>,
    /// It said that there is no internet since then.
    offline: Option<Instant>,
    said: Option<Instant>,
}

/// Of the answer that came up then, so many letters have been said.
type Heard = Option<(Instant, usize)>;

#[derive(PartialEq)]
struct Listed {
    since: Instant,
    /// Each line of it, and whether that was done.
    steps: Vec<(String, bool)>,
}

/// What the agent says, to read.
struct Answer<'a> {
    text: &'a str,
    /// When it came up. Its words can be more since.
    up: Instant,
    /// When it is said, if no more of it comes until then.
    due: Instant,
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
        // Before it hears they would talk to nobody. Nothing is said of that,
        // and that there is no internet is said in full.
        let is_quiet = matches!(state.mood, Mood::Waking | Mood::Offline | Mood::StillOffline);
        let mood = Some(state.mood).filter(|_| !is_quiet).or(self.mood);
        let before = std::mem::replace(&mut self.mood, mood);
        let wants = wants(scene);
        let told = std::mem::replace(&mut self.told, wants.as_ref().map(|(since, _)| *since));
        let is_urgent = self.told.is_some() && self.told != told;
        let is_new = before.is_some() && before != self.mood;
        let is_soon = now < self.calm(now);
        let words = match wants {
            Some((_, words)) if is_urgent => words,
            // It waits, and that was said.
            Some(_) => return None,
            // It says more than the mood that comes with it.
            None => match self.unsaid(scene, now) {
                Some((place, answer, said)) if answer.due <= now => {
                    self.heard[place] = Some((answer.up, answer.text.chars().count()));
                    plain(&answer.text.chars().skip(said).collect::<String>())
                }
                _ if is_soon => return None,
                unsaid => match (self.untold(scene), self.unlisted(scene, now)) {
                    (Some(offline), _) => {
                        self.offline = Some(offline.since);
                        in_words(offline)
                    }
                    (None, Some((listed, words))) => {
                        self.listed = Some(listed);
                        words
                    }
                    (None, None) if is_new && unsaid.is_none() => in_words(&state),
                    (None, None) => return None,
                },
            },
        };
        self.said = Some(now);
        Some(Announcement { words, is_urgent })
    }

    /// When it has something to say although nothing happens until then.
    pub fn changes(&self, scene: &Scene, now: Instant) -> Option<Instant> {
        // All of it waits for what the user says to a question.
        if scene.wait().is_some() {
            return None;
        }
        let answer = self.unsaid(scene, now).map(|(_, answer, _)| answer.due);
        let offline = self.untold(scene).map(|_| self.calm(now));
        let list = self.unlisted(scene, now).map(|_| self.calm(now));
        earliest([answer, offline, list])
    }

    /// From then on it can say what can wait.
    fn calm(&self, now: Instant) -> Instant {
        self.said.map_or(now, |said| (said + APART).max(now))
    }

    /// That there is no internet, when that has not been said.
    fn untold<'a>(&self, scene: &'a Scene) -> Option<&'a State> {
        let offline = scene.moods.without_internet();
        offline.filter(|state| self.offline != Some(state.since))
    }

    /// The list there is, and what has not been said of it: all that is to do,
    /// or what is done since.
    fn unlisted(&self, scene: &Scene, now: Instant) -> Option<(Listed, String)> {
        let list = scene.list(now)?;
        let same = |told: &&Listed| {
            let says = told.steps.iter().map(|(says, _)| says.as_str());
            told.since == list.since && says.eq(list.says())
        };
        let told = self.listed.as_ref().filter(same);
        let is_new = |(n, part): (usize, Part)| match told {
            Some(told) => part == Part::Done && !told.steps[n].1,
            None => part != Part::Done,
        };
        let steps = list.steps.iter().enumerate();
        let new = steps.filter(|(n, step)| is_new((*n, step.part)));
        let new: Vec<&str> = new.map(|(_, step)| step.says).collect();
        let about = match (told, list.steps.first()?.part) {
            (Some(_), _) => "Done: ",
            // It says that itself.
            (None, Part::Title) => "",
            (None, _) => "To do: ",
        };
        (!new.is_empty()).then(|| (Listed::of(&list), format!("{about}{}", new.join("\n"))))
    }

    /// The first answer that has not been said to its end, where that is, and
    /// how much of it has been.
    fn unsaid<'a>(&self, scene: &'a Scene, now: Instant) -> Option<(usize, Answer<'a>, usize)> {
        let there = answers(scene, now).into_iter().zip(self.heard).enumerate();
        let unsaid = there.filter_map(|(place, (answer, heard))| {
            let answer = answer?;
            let same = heard.filter(|(up, _)| *up == answer.up);
            let said = same.map_or(0, |(_, letters)| letters);
            (said < answer.text.chars().count()).then_some((place, answer, said))
        });
        unsaid.min_by_key(|(_, answer, _)| answer.up)
    }
}

impl Listed {
    fn of(list: &List) -> Listed {
        let step = list
            .steps
            .iter()
            .map(|step| (step.says.to_owned(), step.part == Part::Done));
        Listed {
            since: list.since,
            steps: step.collect(),
        }
    }
}

/// In the pill, and on a card. When the app reads them aloud, there is nothing
/// left to say.
fn answers(scene: &Scene, now: Instant) -> [Option<Answer<'_>>; 2] {
    if scene.choices.speaks {
        return [None, None];
    }
    let pill = scene.speech(now).filter(|bubble| bubble.is_to_read());
    let pill = pill.map(|bubble| Answer {
        text: &bubble.text,
        up: bubble.up,
        due: bubble.since + QUIET,
    });
    let card = scene.card(now).and_then(|mark| {
        let there = mark.life.arrived()?;
        Some(Answer {
            text: &mark.drawing.words,
            up: there,
            due: there,
        })
    });
    [pill, card]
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

/// A part of what the agent does, and how far it is.
pub(crate) fn said(part: Part, step: &str) -> String {
    match part {
        Part::Done => format!("{step}, done"),
        Part::Now => format!("{step}, in progress"),
        Part::Title | Part::ToCome => step.to_owned(),
    }
}

fn in_words(state: &State) -> String {
    match state.mood {
        Mood::Error | Mood::Offline => format!("{NAME}: {}", state.words),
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
    use freefall_system::testing::FakeDesk;
    use tokio::sync::watch;

    use super::*;
    use crate::choices::Choices;
    use crate::landing::Landing;
    use crate::stage::Stage;
    use crate::testing::line;
    use crate::touch::Touch;
    use crate::whats_new::WhatsNew;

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

        /// On a card.
        fn answer(&mut self, text: &str, ms: u64) {
            let line = line(&format!("answer \"{text}\""));
            let landing = Landing::find(&FakeDesk::new(), &line, None, None, None, |_| Vec::new());
            self.stage.draw(landing, self.at(ms)).unwrap();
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
        world.stage.hears(false, world.at(12_000));
        world.stage.microphone(true, world.at(12_000));
        assert_eq!(world.said(12_000), None, "they would talk to nobody");
        world.stage.hears(true, world.at(12_800));
        assert_eq!(world.said(12_800), calmly("Dardo is listening"));
        for hears in [false, true] {
            world.stage.hears(hears, world.at(14_500));
            assert_eq!(world.said(14_500), None, "their headset is called once more");
        }

        let (about, stops) = ("Send “Hi” to Ana", "Say “cancel” to stop");
        world
            .stage
            .notice(about, stops, Duration::from_secs(3), world.at(14_600));
        let told = at_once("Dardo: Send “Hi” to Ana. Say “cancel” to stop");
        assert_eq!(world.said(14_600), told, "with how to stop it");
        assert_eq!(world.said(20_000), None, "once");
    }

    #[test]
    fn it_says_once_that_there_is_no_internet_whatever_it_does() {
        const OFFLINE: &str = "No internet. I'll go on when it's back.";
        let mut world = World::new();
        world.stage.microphone(true, world.at(0));
        assert_eq!(world.said(0), calmly("Dardo is listening"));
        world.stage.offline(Some(OFFLINE), world.at(500));
        assert_eq!(world.said(500), None, "too soon after the last one");
        assert_eq!(world.next(500), Some(world.at(1500)), "it does not get lost");
        let told = calmly("Dardo: No internet. I'll go on when it's back.");
        assert_eq!(world.said(1500), told);
        assert_eq!((world.said(9000), world.next(9000)), (None, None), "once");
        world.stage.offline(None, world.at(10_000));
        assert_eq!(world.said(10_000), None, "it listens as before");

        world.stage.microphone(false, world.at(12_000));
        assert_eq!(world.said(12_000), calmly("Dardo is idle"));
        world.stage.mute(true);
        for (label, ms) in [
            (Label::Listening, 20_000),
            (Label::Paused, 30_000),
            (Label::Working, 40_000),
        ] {
            world.stage.offline(None, world.at(ms));
            world.stage.label(label, world.at(ms));
            world.said(ms);
            world.stage.offline(Some(OFFLINE), world.at(ms + 5000));
            assert_eq!(world.said(ms + 5000), told, "{label:?}");
        }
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
        world.answer("At five, in Room 2.", 6100);
        assert_eq!(world.said(6600), None, "the app says it itself");
    }

    #[test]
    fn it_says_an_answer_on_a_card_too() {
        let mut world = World::new();
        // Too long for the pill: right after its words there is a card.
        world
            .stage
            .say("## Today\n- **10:00** Budget\n- 16:00 Design", world.at(0));
        world.answer(r"## Today\n- **10:00** Budget\n- 16:00 Design", 40);
        assert_eq!(world.next(40), Some(world.at(190)), "once it is there");
        assert_eq!(world.said(190), calmly("Today\n- 10:00 Budget\n- 16:00 Design"));
        assert_eq!((world.said(900), world.next(900)), (None, None), "once");

        world.stage.say("Here is **tomorrow**.", world.at(1000));
        world.answer("Nothing yet.", 1100);
        assert_eq!(world.said(1300), None, "first what came first");
        assert_eq!(world.said(1600), calmly("Here is tomorrow."));
        assert_eq!(world.next(1600), Some(world.at(1250)), "then the other");
        assert_eq!(world.said(1610), calmly("Nothing yet."));
        assert_eq!((world.said(9000), world.next(9000)), (None, None));
    }

    #[test]
    fn it_says_what_did_not_work_and_what_was_tried() {
        let mut world = World::new();
        let tried = ["Open it: gone", "Look for it"].map(String::from);
        let landing = Landing::of_failure(&FakeDesk::new(), "I cannot find it.", &tried);
        world.stage.draw(landing, world.at(0)).unwrap();
        let said = "I cannot find it.\n- Open it: gone\n- Look for it";
        assert_eq!((world.said(0), world.said(150)), (None, calmly(said)));
        assert_eq!((world.said(9000), world.next(9000)), (None, None), "once");
    }

    #[test]
    fn it_says_the_list_once_and_then_what_is_done() {
        let mut world = World::new();
        let steps = |steps: &[&str]| steps.iter().map(|&step| step.to_owned()).collect::<Vec<_>>();
        let three = steps(&["Find it", "Copy it", "Send it"]);
        world.stage.label(Label::Working, world.at(0));
        world.stage.plan(&three, 0, world.at(0));
        assert_eq!(
            world.said(0),
            calmly("To do: Find it\nCopy it\nSend it"),
            "more than a mood"
        );
        assert_eq!((world.said(5000), world.next(5000)), (None, None), "once");
        world.stage.plan(&three, 1, world.at(6000));
        assert_eq!(world.said(6000), calmly("Done: Find it"));
        world.stage.plan(&three, 2, world.at(6100));
        assert_eq!(world.said(6100), None, "too soon after the last one");
        world.stage.plan(&three, 3, world.at(6200));
        assert_eq!(world.next(6200), Some(world.at(7500)));
        assert_eq!(world.said(7500), calmly("Done: Copy it\nSend it"));
        assert_eq!((world.said(9500), world.next(9500)), (None, None));

        world.stage.plan(&three, 0, world.at(20_000));
        assert_eq!(
            world.said(20_000),
            calmly("To do: Find it\nCopy it\nSend it"),
            "it is another list"
        );
        world
            .stage
            .plan(&steps(&["Find it", "Ask for it"]), 1, world.at(22_000));
        assert_eq!(
            world.said(22_000),
            calmly("To do: Ask for it"),
            "it has other parts now"
        );

        world.stage.touched(&Touch::DismissPlan, world.at(23_000));
        world.stage.plan(&three, 2, world.at(24_000));
        assert_eq!(world.said(24_000), None, "they have closed it");
    }

    #[test]
    fn it_says_what_is_new_and_what_they_have_tried_of_it() {
        let mut world = World::new();
        let new = |tried| WhatsNew {
            title: "New: tabs have numbers".into(),
            tries: ["Say “one”", "Say “two”"].map(|says| (says.into(), tried)).into(),
        };
        world.stage.whats_new(Some(&new(false)), world.at(0));
        assert_eq!(world.said(0), calmly("New: tabs have numbers\nSay “one”\nSay “two”"));
        assert_eq!((world.said(5000), world.next(5000)), (None, None), "once");
        world.stage.whats_new(Some(&new(true)), world.at(6000));
        assert_eq!(world.said(6000), calmly("Done: Say “one”\nSay “two”"));
    }

    #[test]
    fn what_is_done_waits_for_what_matters_more() {
        let mut world = World::new();
        let steps = ["Find it", "Send it"].map(String::from);
        world.stage.label(Label::Working, world.at(0));
        world.stage.plan(&steps, 0, world.at(0));
        world.said(0);
        world.stage.say("I have it.", world.at(2000));
        world.stage.plan(&steps, 1, world.at(2600));
        assert_eq!(world.said(2600), calmly("I have it."), "first the answer");
        assert_eq!(world.next(2600), Some(world.at(4100)));
        world.stage.ask("Send it", Duration::from_secs(60), world.at(3000));
        assert_eq!(world.said(3000), at_once("Dardo wants to send it"));
        assert_eq!((world.said(5000), world.next(5000)), (None, None));
        world.stage.answered(true, world.at(6000));
        assert_eq!(world.said(6000), calmly("Done: Find it"));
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
