//! How a task ended: for the user, for the task list and for the tasks after it.

use freefall_data::End;
use freefall_kernel::redact::redact;
use freefall_kernel::{Platform, egress};
use freefall_live::Failure;
use freefall_planner::Outcome;
use freefall_text::text::{len, prefix, squash};

use super::Planning;
use crate::session::board::Ending;
use crate::session::floor::Stop;
use crate::session::trace::Trace;

pub(super) const MAX_MESSAGE: usize = 300;

impl Planning {
    /// For the tasks after this one. `said`: the last words for the user.
    pub(super) fn remember(&self, task: u64, title: &str, outcome: &Outcome, said: &str) {
        let place = &self.place;
        let by_user = place.board.is_by_user(task);
        let (now, mode) = (place.clock.now(), place.terms.mode());
        self.memory.remember(now, mode, title, &result(outcome, said), by_user);
    }

    /// How it ended, for the user and the task list.
    pub(super) fn report(&self, task: u64, outcome: &Outcome, model: &str) -> Ending {
        let Some(problem) = outcome.problem() else {
            let words = outcome.words().unwrap_or(outcome.as_str());
            self.place.board.note(task, words);
            return match outcome {
                Outcome::Asked { .. } => Ending::Asked,
                _ => Ending::Done,
            };
        };
        let message = match outcome.is_late() {
            true => with_hint(&problem, self.slow_model_hint(model)),
            false => problem,
        };
        match outcome {
            // It may be done.
            Outcome::Unverified { .. } => self.place.error(outcome.as_str(), &message),
            _ => self.place.failed(outcome.as_str(), Failure::because(&message)),
        }
        // Never to be read as a success.
        let note = match outcome {
            Outcome::Unverified { claim, .. } if !claim.is_empty() => {
                prefix(&format!("Not verified: {}", squash(&redact(claim))), MAX_MESSAGE).to_owned()
            }
            _ => message,
        };
        self.place.board.note(task, &note);
        Ending::Stopped
    }

    /// The model could not do it, and has told the user so.
    pub(super) fn did_not_work(&self, task: u64, title: &str, failure: &Failure) -> Ending {
        self.remember(task, title, &Outcome::Stopped(failure.to_string()), "");
        self.place.board.note(task, &failure.what);
        Ending::Stopped
    }

    /// The same, for the record. `stop`: why it had to stop, if it had to.
    pub(super) fn record(&self, task: u64, ending: Ending, stop: Option<Stop>, trace: &Trace) {
        match (ending, stop) {
            (Ending::Done, _) => trace.ends(End::Done),
            (Ending::Asked, _) => trace.ends(End::Asked),
            (Ending::MadeRoom, _) => {
                self.unbegun.borrow_mut().extend(trace.did_nothing().then_some(task));
                trace.ends(End::WentOn);
            }
            (Ending::Stopped, Some(_)) => trace.ends(End::Stopped),
            (Ending::Stopped, None) => {
                let notes = self.place.board.describe(task).and_then(|task| task.notes);
                trace.fails(notes.iter().flatten().last().map_or("", |why| why));
            }
        }
    }

    /// It never got to work, or broke.
    pub(super) fn gave_up(&self, task: u64, code: &str, message: String) -> Ending {
        self.place.error(code, &message);
        self.place.board.note(task, &message);
        Ending::Stopped
    }

    /// What helps when a model on this computer takes too long. A screenshot
    /// is a lot of work for a small one.
    fn slow_model_hint(&self, model: &str) -> &'static str {
        if !egress::is_local(egress::Job::Planner, model, &self.place.config) {
            return "";
        }
        match self.place.terms.platform {
            Platform::Linux => {
                " The model on this computer is too slow for this screenshot size: start the Linux client with \
                 --max-width 1280 to send smaller screenshots, or pick a smaller model."
            }
            _ => " The model on this computer is too slow: pick a smaller model.",
        }
    }
}

/// What came of a task, for the tasks after it.
fn result(outcome: &Outcome, said: &str) -> String {
    let status = outcome.as_str();
    match (outcome, outcome.words().or(Some(said).filter(|said| !said.is_empty()))) {
        (Outcome::Done { .. }, words) => words.unwrap_or(status).to_owned(),
        (_, Some(words)) => format!("not finished ({status}); {words}"),
        (_, None) => format!("not finished ({status})"),
    }
}

/// The hint is never cut.
fn with_hint(message: &str, hint: &str) -> String {
    format!("{}{hint}", prefix(message, MAX_MESSAGE - len(hint)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_result_of_a_task_is_in_its_own_words() {
        let done = |summary: Option<&str>| Outcome::Done {
            summary: summary.map(Into::into),
        };
        for (outcome, said, text) in [
            (done(Some("sent")), "bye", "sent"),
            (done(None), "bye", "bye"),
            (done(None), "", "done"),
            (
                Outcome::Stopped("press cmd+q (denied)".into()),
                "",
                "not finished (stopped); press cmd+q (denied)",
            ),
            (
                Outcome::OutOfTurns(6),
                "still at it",
                "not finished (max_turns); still at it",
            ),
            (Outcome::OutOfTime, "", "not finished (timeout)"),
        ] {
            assert_eq!(result(&outcome, said), text);
        }
    }
}
