//! A yes or no question about the screen, for a judge that sees it.

use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::decider::{Answer, Kind};
use freefall_kernel::{Decider, Observation, Question, SessionClock};
use freefall_live::{Act, Eyes, Finder};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::pace::Pace;

const LIMIT: Duration = Duration::from_secs(8);
/// An action from longer ago has shown its effect.
const SETTLED: Duration = Duration::from_secs(1);

pub struct Check {
    judge: Rc<dyn Decider>,
    eyes: Eyes,
    clock: SessionClock,
    /// It knows when the last action ended.
    pace: Rc<Pace>,
}

impl Check {
    /// `None`: nobody here can answer (`can_check`).
    pub fn new(finder: &Finder, clock: SessionClock, pace: Rc<Pace>) -> Option<Check> {
        Some(Check {
            judge: judge(finder)?,
            eyes: finder.eyes.clone(),
            clock,
            pace,
        })
    }

    /// The answer is for the model to read.
    pub async fn ask(&self, question: &str) -> Value {
        match self.probability(question).await {
            Ok(yes) => json!({
                "ok": true,
                "answer": if yes >= 0.5 { "yes" } else { "no" },
                "probability": (yes * 100.0).round() / 100.0,
            }),
            Err(why) => json!({"ok": false, "error": why}),
        }
    }

    async fn probability(&self, question: &str) -> Result<f64, String> {
        let frame = match self.pace.acted().filter(|ended| ended.elapsed() < SETTLED) {
            Some(ended) => self.eyes.look_after(Act::ended(self.clock.at(ended))).await,
            None => self.eyes.look(),
        };
        let frame = frame.ok_or_else(|| format!("the screen cannot be shown now: {}", self.eyes.why_not()))?;
        let question = [Question {
            name: "check".into(),
            kind: Kind::Predicate,
            instructions: question.to_owned().into(),
        }];
        let about = Observation {
            images: &[frame],
            ..Observation::default()
        };
        let answers = timeout(LIMIT, self.judge.decide(&question, about)).await;
        let answers = answers.map_err(|_| "no answer in time")?.map_err(|e| e.to_string())?;
        Ok(answers.first().and_then(Answer::probability).ok_or("no answer")?)
    }
}

/// Whether somebody here answers questions about the screen.
pub fn can_check(finder: &Finder) -> bool {
    judge(finder).is_some()
}

fn judge(finder: &Finder) -> Option<Rc<dyn Decider>> {
    finder.judge.clone().filter(|judge| !judge.text_only())
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::time::Duration;

    use freefall_kernel::decider::{Answer, DecideError, Judgment, Kind};
    use freefall_kernel::{Decider, Observation, Question};
    use freefall_live::testing::World;
    use futures_util::future::{LocalBoxFuture, join};
    use serde_json::json;
    use tokio::time::{Instant, advance, sleep};

    use super::*;
    use crate::pace::Work;
    use crate::testing::facts;

    /// It takes a second, and notes what it was asked about which screenshot.
    struct Judge {
        text_only: bool,
        answer: Cell<Result<Option<f64>, &'static str>>,
        takes: Cell<Duration>,
        asked: RefCell<Vec<(String, f64)>>,
    }

    fn judge(text_only: bool) -> Rc<Judge> {
        Rc::new(Judge {
            text_only,
            answer: Cell::new(Ok(Some(0.876))),
            takes: Cell::new(Duration::from_secs(1)),
            asked: RefCell::default(),
        })
    }

    impl Decider for Judge {
        fn name(&self) -> &str {
            "judge"
        }

        fn text_only(&self) -> bool {
            self.text_only
        }

        fn decide<'a>(
            &'a self,
            questions: &'a [Question],
            about: Observation<'a>,
        ) -> LocalBoxFuture<'a, Result<Vec<Answer>, DecideError>> {
            Box::pin(async move {
                let [question] = questions else { panic!("{questions:?}") };
                assert_eq!(question.kind, Kind::Predicate);
                let asked = (question.instructions.to_string(), about.images[0].t);
                self.asked.borrow_mut().push(asked);
                sleep(self.takes.get()).await;
                let answer = self.answer.get().map_err(|why| DecideError::Unreachable(why.into()))?;
                let answer = answer.map(|p| Answer {
                    name: question.name.to_string(),
                    judgment: Judgment::Probability(p),
                    latency_ms: 0.0,
                    backend: "judge".into(),
                });
                Ok(answer.into_iter().collect())
            })
        }
    }

    fn check(world: &World, judge: &Rc<Judge>) -> (Rc<Pace>, Option<Check>) {
        let pace = Rc::new(Pace::new(&facts()));
        let finder = Finder {
            judge: Some(judge.clone()),
            ..world.finder()
        };
        let check = Check::new(&finder, SessionClock::start(), pace.clone());
        (pace, check)
    }

    #[test]
    fn needs_a_judge_that_sees() {
        let (world, pace) = (World::new(), Rc::new(Pace::new(&facts())));
        assert!(Check::new(&world.finder(), SessionClock::start(), pace).is_none());
        assert!(check(&world, &judge(true)).1.is_none());
        assert!(check(&world, &judge(false)).1.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn answers_yes_or_no_and_how_sure() {
        let (world, judge) = (World::new(), judge(false));
        let check = check(&world, &judge).1.unwrap();
        let yes = check.ask("Is it open?").await;
        assert_eq!(yes, json!({"ok": true, "answer": "yes", "probability": 0.88}));
        judge.answer.set(Ok(Some(0.49)));
        assert_eq!(check.ask("Is it open?").await["answer"], "no");
        assert_eq!(judge.asked.borrow()[0], ("Is it open?".into(), 0.0));
    }

    #[tokio::test(start_paused = true)]
    async fn says_why_there_is_no_answer() {
        let (world, judge) = (World::new(), judge(false));
        let check = check(&world, &judge).1.unwrap();
        for (answer, takes, why) in [
            (
                Err("the judge could not be reached"),
                1,
                "the judge could not be reached",
            ),
            (Ok(None), 1, "no answer"),
            (Ok(Some(1.0)), 60, "no answer in time"),
        ] {
            judge.answer.set(answer);
            judge.takes.set(Duration::from_secs(takes));
            assert_eq!(check.ask("Is it open?").await, json!({"ok": false, "error": why}));
        }
        let asked = judge.asked.borrow().len();
        world.hold.report(Some("a password field".into()));
        let hidden = json!({"ok": false, "error": "the screen cannot be shown now: a password field"});
        assert_eq!(check.ask("Is it open?").await, hidden);
        assert_eq!(judge.asked.borrow().len(), asked);
    }

    #[tokio::test(start_paused = true)]
    async fn looks_at_the_screen_after_an_action_not_before() {
        let (world, judge) = (World::new(), judge(false));
        let (pace, check) = check(&world, &judge);
        let check = check.unwrap();
        pace.works(Work::Acting);
        advance(Duration::from_secs(1)).await;
        pace.works(Work::Nothing);
        let reacts = async {
            sleep(Duration::from_millis(200)).await;
            world.push_screen(1.2, Some((0, 0)));
        };
        join(check.ask("Is it open?"), reacts).await;
        assert_eq!(judge.asked.borrow()[0].1, 1.2);
        // Later there is nothing to wait for.
        advance(Duration::from_secs(5)).await;
        let start = Instant::now();
        check.ask("Is it open?").await;
        assert_eq!(start.elapsed(), judge.takes.get());
    }
}
