//! A line for an answer that Freefall shows over the apps, when nothing comes
//! to the front. None of it is for the app beneath.

use std::time::{Duration, Instant};

use freefall_protocol::NotDone;

use super::Runner;
use super::send::LOOK;
use crate::aim::covered_by;
use crate::brake::Ticket;
use crate::order::{Action, Done, Refusal};
use crate::plan::{Route, To};

const NOT_TAKEN: &str = "an answer card covers that place, and only its X takes a press; clear takes it away";

/// One whose X was pressed goes within.
const PATIENCE: Duration = Duration::from_millis(500);

impl Runner {
    /// The answer that the line is for. No picture shows another window of
    /// Freefall that takes a click: there the agent aims at what is beneath.
    pub(super) fn answer_for(&self, action: &Action) -> Option<u32> {
        let at_pointer = matches!(action, Action::HoldMouse(_));
        let pointer = self.held.pointer().filter(|_| at_pointer);
        let window = self.desk.hit(action.place().or(pointer)?)?;
        self.own.drawings().contains(&window).then_some(window)
    }

    /// With events alone, since those say who sends them: a press through
    /// accessibility counts as the user's.
    pub(super) fn act_on(&mut self, answer: u32, action: &Action, ticket: &Ticket) -> Result<Done, Refusal> {
        let own = To::Process(std::process::id() as i32);
        let done = self.send(&self.plan(action), Route::all(own), None, ticket)?;
        if matches!(action, Action::Move(_) | Action::Scroll { .. }) {
            return Ok(done);
        }
        loop {
            let mut windows = self.desk.windows().into_iter();
            let Some(there) = windows.find(|window| window.id == answer) else {
                return Ok(Done::since(Instant::now()));
            };
            if done.at.elapsed() > PATIENCE {
                return Err(Refusal {
                    error: NotDone::OffTargetWindow.saying(NOT_TAKEN).into(),
                    ..covered_by(&there.owner)
                });
            }
            if !ticket.rest(LOOK) {
                return Err(Refusal::new(NotDone::Interrupted).since(done.at));
            }
        }
    }
}
