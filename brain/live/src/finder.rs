//! Finds what a description names. The accessibility tree first: it costs
//! nothing. Then a question to a fast judge about the elements in it, and
//! last a model that points at the screenshot.

use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::decider::{Judgment, Kind};
use freefall_kernel::{Decider, Model, Observation, Question};
use freefall_lines::{Element, Point, quote};
use freefall_text::text::prefix;
use tokio::time::{Instant, timeout};

use crate::desk::Desk;
use crate::eyes::Eyes;
use crate::matching::{Fit, best, is_icon, reading_order};
use crate::pointing::point_at;

/// Between two looks at the accessibility tree when the screen stays still.
const POLL: Duration = Duration::from_millis(250);
/// Nothing comes any more on a screen that has been still for so long.
const NOTHING_COMES: Duration = Duration::from_millis(300);
const JUDGE_LIMIT: Duration = Duration::from_secs(6);
const POINTING_LIMIT: Duration = Duration::from_secs(15);
/// The judge reads this many elements at most.
const MAX_CHOICES: usize = 40;
/// Less sure than this is a guess.
const SURE: f64 = 0.4;
const NONE_OF_THEM: &str = "none of these";
/// Of an element's text, in a question.
const VALUE_SHOWN: usize = 40;

/// A place on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub at: Point,
    pub label: String,
}

impl From<&Element> for Found {
    fn from(element: &Element) -> Found {
        Found {
            at: element.area.center(),
            label: element.describe(),
        }
    }
}

pub struct Finder {
    pub desk: Rc<dyn Desk>,
    pub eyes: Eyes,
    /// Picks an element when no name fits. It has to read: the offline word
    /// check knows no more than the names already told.
    pub judge: Option<Rc<dyn Decider>>,
    /// Sees the screenshot.
    pub pointer: Option<Rc<dyn Model>>,
}

impl Finder {
    /// `patience`: how long to wait for an element that may be about to
    /// appear. Meanwhile only a name that fits as well as `enough` is taken.
    pub async fn find(&self, target: &str, patience: Duration, enough: Fit) -> Option<Found> {
        let end = Instant::now() + patience;
        let mut listed = vec![];
        loop {
            let seen = self.eyes.changes();
            let Some(elements) = self.desk.elements().await else {
                break;
            };
            let comes_within = match best(target, &elements) {
                Some((element, fit)) if fit >= enough => return Some(element.into()),
                // The wrong click costs more than the wait.
                Some((_, Fit::Part)) => patience,
                _ => NOTHING_COMES,
            };
            listed = elements;
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || self.eyes.still_for() >= comes_within {
                break;
            }
            // It usually appears together with a new frame.
            self.eyes.wait_change(seen, left.min(POLL)).await;
        }
        if let Some((element, _)) = best(target, &listed) {
            return Some(element.into());
        }
        if let Some(element) = self.choose(target, listed).await {
            return Some((&element).into());
        }
        self.point(target).await
    }

    async fn choose(&self, target: &str, mut elements: Vec<Element>) -> Option<Element> {
        let judge = self.judge.as_ref()?;
        elements.retain(|e| e.area.w > 0 && e.area.h > 0 && !is_icon(e));
        elements.truncate(MAX_CHOICES);
        if elements.is_empty() {
            return None;
        }
        // Numbered in reading order, so "the one below Save" has an answer.
        elements.sort_by_key(reading_order);
        let mut options: Vec<String> = elements.iter().enumerate().map(|(i, e)| option(i + 1, e)).collect();
        options.push(NONE_OF_THEM.into());
        let question = [Question {
            name: "target".into(),
            kind: Kind::Choice(options.clone()),
            instructions: format!(
                "Elements of the app on screen, in reading order (top to bottom). Which one does the user mean by: {}?",
                quote(target)
            )
            .into(),
        }];
        let answers = timeout(JUDGE_LIMIT, judge.decide(&question, Observation::default())).await;
        let answer = answers.ok()?.ok()?.pop()?;
        let Judgment::Choice {
            choice,
            probabilities,
            confidence,
        } = answer.judgment
        else {
            return None;
        };
        let sure = probabilities.get(&choice).copied().or(confidence).unwrap_or(1.0);
        let i = options.iter().position(|option| *option == choice)?;
        (sure >= SURE && i < elements.len()).then(|| elements.swap_remove(i))
    }

    async fn point(&self, target: &str) -> Option<Found> {
        let (model, frame) = (self.pointer.as_ref()?, self.eyes.look()?);
        let at = timeout(POINTING_LIMIT, point_at(&**model, target, &frame)).await;
        Some(Found {
            at: at.ok()?.ok()??,
            label: target.to_owned(),
        })
    }
}

fn option(number: usize, element: &Element) -> String {
    let what = element.describe();
    match prefix(&element.value, VALUE_SHOWN) {
        "" => format!("{number}. {what}"),
        value => format!("{number}. {what} = {}", quote(value)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{World, button};
    use freefall_kernel::decider::DecideError;
    use freefall_kernel::testing::{ScriptedDecider, ScriptedModel};
    use tokio::time::sleep;

    const PATIENCE: Duration = Duration::from_millis(1500);

    fn place(at: Point, label: &str) -> Option<Found> {
        Some(Found {
            at,
            label: label.into(),
        })
    }

    #[tokio::test(start_paused = true)]
    async fn a_name_in_the_accessibility_tree_is_enough() {
        let world = World::new();
        world.desk.shows([button("Save", 100, 40)]);
        let start = Instant::now();
        let found = world.finder().find("the Save button", PATIENCE, Fit::More).await;
        assert_eq!(found, place((120, 50), "button \"Save\""));
        assert!(start.elapsed().is_zero());
    }

    #[tokio::test(start_paused = true)]
    async fn waits_for_something_that_is_about_to_appear() {
        let world = World::new();
        world.desk.shows([]);
        let appears = async {
            sleep(Duration::from_millis(100)).await;
            world.desk.shows([button("Save", 100, 40)]);
            world.push_screen(0.1, Some((0, 0)));
        };
        let start = Instant::now();
        let finder = world.finder();
        let (found, ()) = futures_util::future::join(finder.find("Save", PATIENCE, Fit::More), appears).await;
        assert_eq!(found.unwrap().at, (120, 50));
        assert_eq!(start.elapsed().as_millis(), 100, "the new frame wakes it");
        // Without a frame it looks again on its own.
        world.desk.shows([]);
        let appears = async {
            sleep(Duration::from_millis(100)).await;
            world.desk.shows([button("Save", 100, 40)]);
        };
        let start = Instant::now();
        let (found, ()) = futures_util::future::join(finder.find("Save", PATIENCE, Fit::More), appears).await;
        assert!(found.is_some());
        assert_eq!(start.elapsed(), POLL);
        // On a screen where nothing changes any more, nothing comes.
        let start = Instant::now();
        assert_eq!(finder.find("Discard", PATIENCE, Fit::More).await, None);
        assert_eq!(start.elapsed(), POLL);
        // And it does not wait for ever for one that always moves.
        let start = Instant::now();
        let video = async {
            for i in 0..30 {
                world.push_screen(world.clock.now(), Some((i, 0)));
                sleep(Duration::from_millis(100)).await;
            }
        };
        let gives_up = async {
            assert_eq!(finder.find("Discard", PATIENCE, Fit::More).await, None);
            assert_eq!(start.elapsed(), PATIENCE);
        };
        futures_util::future::join(video, gives_up).await;
    }

    #[tokio::test(start_paused = true)]
    async fn half_a_name_does_when_nothing_better_comes() {
        let world = World::new();
        let playlists = || button("Playlists", 10, 0);
        world.desk.shows([playlists()]);
        let loads = async {
            sleep(Duration::from_millis(400)).await;
            world.desk.shows([playlists(), button("Play", 100, 40)]);
            world.push_screen(0.4, Some((0, 0)));
        };
        let finder = world.finder();
        let (found, ()) = futures_util::future::join(finder.find("Play", PATIENCE, Fit::More), loads).await;
        assert_eq!(found.unwrap().label, "button \"Play\"");
        world.desk.shows([playlists()]);
        let start = Instant::now();
        for waited in [PATIENCE, PATIENCE] {
            let found = finder.find("Play", PATIENCE, Fit::More).await;
            assert_eq!(found.unwrap().label, "button \"Playlists\"");
            assert_eq!(start.elapsed(), waited, "it was still for as long already");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn asks_the_judge_when_no_name_fits() {
        let world = World::new();
        let judge = Rc::new(ScriptedDecider::default());
        let mut finder = world.finder();
        finder.judge = Some(judge.clone());
        world.desk.shows([button("Discard", 100, 80), button("Keep", 100, 40)]);
        for (choice, found) in [
            ("1. button \"Keep\"", place((120, 50), "button \"Keep\"")),
            ("2. button \"Discard\"", place((120, 90), "button \"Discard\"")),
            (NONE_OF_THEM, None),
            ("3. button \"Other\"", None),
        ] {
            judge.choice.replace(Some(choice.into()));
            assert_eq!(
                finder.find("the upper one", Duration::ZERO, Fit::More).await,
                found,
                "{choice}"
            );
        }
        judge.error.replace(Some(DecideError::Unreachable("no".into())));
        assert_eq!(finder.find("the upper one", Duration::ZERO, Fit::More).await, None);
        // An app that lists nothing leaves nothing to choose from.
        let mut clock = button("Clock", 900, 0);
        clock.role = "AXMenuBarItem".into();
        for listed in [vec![], vec![clock]] {
            world.desk.shows(listed);
            judge.asked.borrow_mut().clear();
            assert_eq!(finder.find("the upper one", Duration::ZERO, Fit::More).await, None);
            assert!(judge.asked.borrow().is_empty());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_points_at_what_accessibility_does_not_list() {
        let world = World::new();
        let model = ScriptedModel::new(["click 200 100", "say \"not found\""]);
        let mut finder = world.finder();
        finder.pointer = Some(model.clone());
        // An app that cannot answer is not asked twice.
        let start = Instant::now();
        assert_eq!(
            finder.find("the red dot", PATIENCE, Fit::More).await,
            place((200, 100), "the red dot")
        );
        assert_eq!(finder.find("the blue dot", PATIENCE, Fit::More).await, None);
        assert!(start.elapsed().is_zero());
        // It never sees what the app hides.
        world.hold.report(Some("a password field".into()));
        assert_eq!(finder.find("the red dot", PATIENCE, Fit::More).await, None);
        assert_eq!(model.turns(), 2);
    }
}
