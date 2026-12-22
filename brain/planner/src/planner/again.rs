//! After a call to the model that failed: once more, or what the user hears.

use freefall_kernel::ModelError;
use freefall_kernel::clock::seconds;
use tokio::time::sleep;

use super::Planner;
use crate::outcome::{MAX_CAUSE, Outcome};

/// The kinds of failure a turn was already planned again for.
#[derive(Default)]
pub(super) struct Tried {
    unreadable: bool,
    blip: bool,
}

impl Tried {
    pub(super) fn any(&self) -> bool {
        self.unreadable || self.blip
    }
}

impl Planner {
    /// Whether to plan the turn again after a failed call that ran nothing:
    /// once for a reply the server could not read, and once for a busy server
    /// or a broken connection.
    pub(super) async fn worth_another_try(&self, error: &ModelError, tried: &mut Tried) -> bool {
        if error.unreadable_reply() && !std::mem::replace(&mut tried.unreadable, true) {
            self.runner.story.tell(
                "Your last reply could not be read by the model server. Answer in plain command lines only, one per \
                 line, with no XML or tool-call markup.",
            );
            return true;
        }
        match error.blip_delay() {
            Some(wait) if !std::mem::replace(&mut tried.blip, true) => {
                sleep(seconds(wait)).await;
                true
            }
            _ => false,
        }
    }

    pub(super) fn call_failed(&self, error: &ModelError, tried: &Tried) -> Outcome {
        let tries = if tried.blip { " after one retry" } else { "" };
        let mut failed = Outcome::call_failed(self.minds.model.name(), error, tries);
        if let Outcome::Failed { why, .. } = &mut failed
            && tried.unreadable
            && error.unreadable_reply()
        {
            let cause: String = error.to_string().chars().take(MAX_CAUSE).collect();
            *why = format!(
                "the model server could not read the model's reply twice in a row, so the task stopped ({cause}). Try \
                 again, or pick another model."
            );
        }
        failed
    }
}
