//! One task, turn by turn: show the model the screen, run the lines it
//! writes while it is still writing, check what happened, and ask again.

mod again;
mod ask;
mod judge;
#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};
use std::ops::ControlFlow::{self, Break, Continue};
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::job::unless;
use freefall_kernel::online::Online;
use freefall_kernel::{Decider, Frame, Model};
use serde_json::json;
use tokio::time::Instant;

use self::again::Tried;
use self::ask::Cut;
use crate::circles::Circles;
use crate::outcome::Outcome;
use crate::prompt::AppNotes;
use crate::runner::{Parts, Runner};
use crate::surprise::Restless;

/// How long the first frame of a session may take.
const FIRST_FRAME: Duration = Duration::from_secs(5);

/// How long a run waits while the client does not send the screen.
const HELD_AT_MOST: Duration = Duration::from_secs(30);

/// The client just resumed: its next frame is on the way.
const AFTER_HOLD: Duration = Duration::from_secs(2);

/// An app that lacks a permission says so itself.
const LATE: &str = "the picture of the screen is late: the computer is busy";

/// What the session tells the model besides the task.
pub struct Briefing {
    /// Said every turn. They can hold the user's memory, so the journal never
    /// sees them.
    pub hints: Vec<String>,
    /// The user's notes for the app in front.
    pub app_notes: Box<dyn Fn() -> Option<AppNotes>>,
}

/// Who thinks during a run.
pub struct Minds {
    pub model: Rc<dyn Model>,
    /// Whether it can be reached.
    pub online: Online,
    /// Judges the screen while the model works. Without one nobody notices
    /// that a plan is stale or that the task is already complete.
    pub decider: Option<Rc<dyn Decider>>,
    /// Looks at the screen once the model says done. Without one nothing is
    /// verified.
    pub checker: Option<Rc<dyn Decider>>,
}

pub struct Planner {
    pub(crate) runner: Rc<Runner>,
    pub(crate) minds: Minds,
    briefing: Briefing,
    pub(crate) restless: Restless,
    circles: RefCell<Circles>,
    /// The model heard that the screen does not show its task done, and has
    /// not acted since.
    doubted: Cell<bool>,
}

impl Planner {
    pub fn new(runner: Rc<Runner>, minds: Minds, briefing: Briefing) -> Planner {
        Planner {
            runner,
            minds,
            briefing,
            restless: Restless::default(),
            circles: RefCell::default(),
            doubted: Cell::default(),
        }
    }

    /// Work until the task is done, the user stops it or it gets nowhere. The
    /// mouse button is let go however it ends.
    pub async fn run(&self) -> Outcome {
        let outcome = unless(self.runner.halt.stop_asked(), self.turns())
            .await
            .unwrap_or_else(Outcome::Stopped);
        self.runner.let_go().await;
        self.runner.update_clocks();
        self.parts()
            .journal
            .note("run", json!({"ended": outcome.as_str(), "problem": outcome.problem()}));
        outcome
    }

    pub(crate) fn parts(&self) -> &Parts {
        self.runner.parts()
    }

    async fn turns(&self) -> Outcome {
        let settings = &self.parts().settings;
        let start = Instant::now();
        // The last turn acted as it meant to: maybe there is nothing left.
        let mut maybe_done = false;
        for n in 1..=settings.max_turns {
            if start.elapsed() > settings.max_time {
                return Outcome::OutOfTime;
            }
            match self.turn(n, maybe_done).await {
                Continue(whole) => maybe_done = whole,
                Break(outcome) => return outcome,
            }
        }
        Outcome::OutOfTurns(settings.max_turns)
    }

    async fn turn(&self, n: u32, maybe_done: bool) -> ControlFlow<Outcome, bool> {
        let runner = &self.runner;
        if runner.halt.new_turn() {
            runner.let_go().await; // it was cut short, maybe in the middle of a stroke
        }
        let changes = self.parts().ring.changes();
        let mut tried = Tried::default();
        let shown = loop {
            // The screen may be another one by then.
            self.minds.online.comes().await;
            let frames = match self.frames().await {
                Ok(frames) => frames,
                Err(why) => return Break(Outcome::failed(why)),
            };
            match self.ask(n, &frames, maybe_done && !tried.any()).await {
                Ok(true) => break frames.last().cloned(),
                // The next turn goes on from what it did.
                Ok(false) => {
                    self.settle().await;
                    return Continue(false);
                }
                Err(Cut::Done) => return Break(Outcome::Done { summary: None }),
                Err(Cut::Failed(_, 0)) if !self.minds.online.is() => {}
                Err(Cut::Failed(error, lines)) => {
                    if lines > 0 || !self.worth_another_try(&error, &mut tried).await {
                        return Break(self.call_failed(&error, &tried));
                    }
                }
            }
        };
        if let Some(why) = runner.halt.stopped() {
            return Break(Outcome::Stopped(why));
        }
        let turned = runner.turned();
        self.judge(n, &turned, changes, shown).await?;
        Continue(turned.is_whole())
    }

    /// The newest frames, oldest first, that a plan can be made from.
    pub(crate) async fn frames(&self) -> Result<Vec<Rc<Frame>>, String> {
        let Parts {
            ring, hold, settings, ..
        } = self.parts();
        if ring.wait_for(|_| true, FIRST_FRAME).await.is_none() && !hold.is_on() {
            return Err(LATE.into());
        }
        let trusted = |f: &Frame| hold.trusts(f);
        let found = match ring.wait_for(trusted, HELD_AT_MOST).await {
            None if !hold.is_on() => ring.wait_for(trusted, AFTER_HOLD).await,
            found => found,
        };
        if found.is_none() {
            return Err(format!("the app stopped sending the screen: {}", hold.why()));
        }
        let mut frames = ring.latest(settings.frames_per_turn.max(1));
        frames.retain(|f| hold.trusts(f));
        Ok(frames)
    }
}
