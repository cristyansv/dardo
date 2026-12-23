//! What a finished turn means for the run.

use std::ops::ControlFlow::{self, Break, Continue};
use std::rc::Rc;

use freefall_kernel::Frame;

use super::Planner;
use crate::circles::{AGAIN, Round};
use crate::outcome::Outcome;
use crate::repeats::Repeat;
use crate::runner::{Parts, Turned};
use crate::verify::Look;

impl Planner {
    /// What a finished turn means for the run.
    pub(super) async fn judge(
        &self,
        n: u32,
        turned: &Turned,
        changes: u64,
        shown: Option<Rc<Frame>>,
    ) -> ControlFlow<Outcome> {
        let (runner, settings) = (&self.runner, &self.parts().settings);
        if turned.acted {
            self.doubted.set(false);
        }
        if settings.guide() && turned.ran && (turned.done.is_some() || !turned.inspected) {
            // Answered: the user acts next. When every line was refused, the
            // model gets another turn with the reasons.
            let said = runner.story.said();
            let words = || said[said.len().saturating_sub(2)..].join(" ");
            let summary = turned.done.clone().unwrap_or_else(words);
            return Break(Outcome::Done {
                summary: Some(if summary.is_empty() { "answered".into() } else { summary }),
            });
        }
        if let Some(claim) = &turned.done {
            return self.check_done(n, claim, changes, shown).await;
        }
        if let Some(question) = runner.story.said().last().filter(|_| turned.asks()) {
            // Another turn would only ask again on the same screen.
            return Break(Outcome::Asked {
                question: question.clone(),
            });
        }
        self.settle().await;
        self.progress(changes, shown).await
    }

    /// The model said done. Believe it when the screen shows it.
    async fn check_done(&self, n: u32, claim: &str, changes: u64, shown: Option<Rc<Frame>>) -> ControlFlow<Outcome> {
        let settings = &self.parts().settings;
        let done = || {
            Break(Outcome::Done {
                summary: Some(claim.into()),
            })
        };
        let unverified = |why: String| {
            Break(Outcome::Unverified {
                claim: claim.into(),
                why: format!("the model said done, {why}"),
            })
        };
        let reacted = self.settle().await;
        let doubt = match self.verify(claim, reacted).await {
            Look::Shown => return done(),
            Look::Unknown(_) if settings.dry_run() => return done(),
            // It may well have worked: no answer is no reason to do it again.
            Look::Unknown(why) => return unverified(why),
            Look::Doubt(why) => why,
        };
        if settings.dry_run() {
            return unverified(format!("but {doubt}; in a dry run the screen never changes"));
        }
        if self.doubted.replace(true) {
            return unverified(format!("but {doubt}"));
        }
        self.progress(changes, shown).await?;
        if n >= settings.max_turns {
            return unverified(format!("but {doubt}; no turns left"));
        }
        self.runner.story.tell(format!(
            "You wrote done, but {doubt}. Look again and do what is missing. If nothing is, reply with done alone. Do \
             not send, post or pay again unless the screen shows that it failed the first time."
        ));
        Continue(())
    }

    /// Give the screen time to react to the last action. False when a click or
    /// a Return changed nothing: the model hears it.
    pub(super) async fn settle(&self) -> bool {
        let Parts { settings, ring, .. } = self.parts();
        if settings.dry_run() {
            return true;
        }
        let advice = self.runner.reaction.settle(ring, settings.reaction.as_secs_f64()).await;
        let reacted = advice.is_none();
        advice.into_iter().for_each(|a| self.runner.story.tell(a));
        reacted
    }

    /// Notice a run that goes round in circles.
    async fn progress(&self, changes: u64, shown: Option<Rc<Frame>>) -> ControlFlow<Outcome> {
        let moved = self.parts().ring.changes() > changes;
        let did = self.runner.repeats.borrow().did();
        let mut circles = self.circles.take();
        let round = match did {
            Some(did) => circles.turn(did, shown).await,
            None => Round::New,
        };
        self.circles.replace(circles);
        match self.runner.repeats.borrow_mut().end_turn(moved) {
            Repeat::No if round == Round::Stuck => return Break(Outcome::Stuck(vec![])),
            Repeat::No if round == Round::Again => self.runner.story.tell(AGAIN),
            Repeat::No => {}
            Repeat::Stuck(lines) => return Break(Outcome::Stuck(lines)),
            Repeat::First(lines) => self.runner.story.tell(format!(
                "You wrote exactly the same actions as last turn: {}. They did not finish the task. Do something \
                 different, or say what is blocking you. The same actions again will be skipped.",
                lines.join("; ")
            )),
        }
        Continue(())
    }
}
