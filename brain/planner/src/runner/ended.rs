//! How a line ended, and what that means for the lines after it.

use freefall_gate::Verdict;
use freefall_lines::{Command, Hold, Verb};
use freefall_protocol::NotDone;
use serde_json::json;

use super::send::Sent;
use super::{Runner, Step};
use crate::forecast::Planned;
use crate::hands::Ran;
use crate::reaction::Posted;
use crate::refusal::{self, Refusal};
use crate::story::{Ended, How};

/// What the model is told when the user said something else than yes or no.
const INSTEAD: &str = "The user was asked about your last command and said something else: read it there. If it asks \
                       something, answer it with say. If it changes the task, do that now. Only then write that command \
                       again, if it still fits: it waits for their yes.";

/// What it is told when its line went out and the app saw that nothing came of
/// it. An app that takes its time looks the same as one that did nothing.
pub(super) fn came_to_nothing(code: NotDone) -> Option<&'static str> {
    Some(match code {
        NotDone::StillThere => {
            "the text is still in its field, so do not say that it was sent. Look first: a page may be busy with it, \
             then wait and look again. Or Return begins a new line there, and a button sends it"
        }
        NotDone::NotClosed => {
            "it is still open, so do not say that it is closed. Look first: the app may be slow, or the keys may do \
             something else there"
        }
        NotDone::AsksFirst => {
            "nothing is closed yet: the app asks something first. Read it, and answer it only the way the user wants. \
             When you do not know that, ask them"
        }
        NotDone::NotMoved => {
            "the tab is not where it was dropped, so do not say that it was moved there. Look first: it may have to go \
             further, or the one beside it has moved"
        }
        _ => return None,
    })
}

/// The same, when what it clicked is greyed out.
pub(super) fn greyed_out(verdict: &Verdict) -> String {
    let it = verdict.on().unwrap_or("it".into());
    NotDone::ElementDisabled.saying(format_args!(
        "{it} is greyed out, so do not say that it worked. Look first: something before it may have to be filled in or \
         ticked, or a page is busy"
    ))
}

/// The same, when it typed into something that may take no text.
pub(super) fn not_seen() -> String {
    NotDone::NotSeen.saying(
        "what has the keys may take no text, as a list does, so do not say that it is written, and send nothing. Look \
         first whether the text stands where it belongs. If it does, go on. If it does not, click where it goes and \
         type it again. If the picture does not show that app, tell the user and do not type it again",
    )
}

/// Refusals in a row that the model may work around before the run stops.
const MAX_RECOVERIES: u32 = 2;

/// Why a line did not run.
pub(super) enum Miss {
    /// The run or the turn is over.
    Stopped,
    /// It may not run as things are.
    Refused(Refusal),
    /// The gate or the user said no.
    Denied(String),
    /// The user was asked, and said this instead.
    Answered(String),
    /// The screen it was written for is gone.
    Outdated(String),
    /// It went out, and nothing came of it for this reason.
    DidNothing(String),
    /// It went out and failed, or could not go out.
    Failed(String),
}

impl Runner {
    pub(super) fn ran(
        &self,
        step: Step,
        Sent {
            id,
            ran,
            before,
            would_ask,
            on,
        }: Sent,
    ) -> Ran {
        let Step {
            cmd,
            planned,
            mut marks,
            ..
        } = step;
        marks.posted = Some(ran.posted.at);
        if cmd.acts() {
            self.reaction.ran(&cmd, ran.posted, before);
            self.recoveries.set(0);
            self.turned.borrow_mut().acted = true;
            self.unseen.add(id, marks);
        }
        self.follow_mouse(&cmd, &planned);
        let how = if would_ask {
            How::WouldAsk
        } else if ran.stepped_aside {
            How::MadeWay
        } else if ran.stayed_behind {
            How::StayedBehind
        } else {
            How::Ran
        };
        self.ended_on(&cmd, on, how, Some(ran.posted));
        self.parts.hands.clocks(id, &marks);
        self.update_clocks();
        ran
    }

    fn follow_mouse(&self, cmd: &Command, planned: &Planned) {
        let mut down = self.mouse_down.borrow_mut();
        match cmd.verb {
            Verb::Hold(Hold::Mouse(button)) => down.extend(planned.presses_at.map(|at| (button, at))),
            Verb::Release(Some(Hold::Mouse(button))) => drop(down.remove(&button)),
            Verb::Release(None) => down.clear(),
            _ => {}
        }
    }

    pub(super) fn missed(&self, cmd: &Command, miss: Miss) {
        self.parts.forecast.borrow_mut().did_not_run(cmd);
        match miss {
            Miss::Stopped => self.ended(cmd, How::Skipped("skipped: interrupted".into())),
            Miss::Refused(Refusal { why, advice, ends_turn }) => {
                self.ended(cmd, How::Skipped(why));
                advice.into_iter().for_each(|a| self.story.tell(a));
                self.turned.borrow_mut().refused |= ends_turn;
            }
            Miss::Denied(why) => {
                self.ended(cmd, How::Denied(why));
                self.give_up();
            }
            Miss::Answered(words) => {
                self.ended(cmd, How::Answered(words));
                self.story.tell(INSTEAD);
                self.end_turn();
            }
            Miss::Outdated(why) => {
                self.failed(cmd, &why);
                self.end_turn();
            }
            Miss::DidNothing(why) => {
                self.failed(cmd, &why);
                self.end_turn();
            }
            Miss::Failed(why) => {
                if cmd.acts() {
                    // It may have reached the app: give the screen time to react.
                    self.reaction.sent(Posted {
                        at: self.parts.clock.now(),
                        client_at: None,
                    });
                }
                self.failed(cmd, &why);
                self.recover(cmd, &why);
            }
        }
    }

    fn failed(&self, cmd: &Command, why: &str) {
        self.ended(cmd, How::Failed(why.into()));
        self.story.tell(format!("{} failed: {why}", cmd.written));
    }

    pub(super) fn ended(&self, cmd: &Command, how: How) {
        self.ended_on(cmd, None, how, None);
    }

    fn ended_on(&self, cmd: &Command, on: Option<String>, how: How, posted: Option<Posted>) {
        self.parts.journal.note(
            "line",
            json!({"line": cmd.to_string(), "on": on, "how": how.to_string()}),
        );
        let line = Ended {
            line: cmd.written.clone(),
            on,
            how,
            posted,
        };
        self.parts.journal.ended(cmd, &line);
        self.story.ended(line);
    }

    /// After a line failed: go on, let the model try another way, or stop.
    fn recover(&self, cmd: &Command, why: &str) {
        if cmd.draws() || matches!(cmd.verb, Verb::Inspect(_)) {
            return; // nothing was acted on
        }
        match refusal::way_around(why, self.parts.settings.mode) {
            Some(hint) if self.recoveries.get() < MAX_RECOVERIES => {
                self.recoveries.set(self.recoveries.get() + 1);
                self.story.tell(format!("{} did not run: {hint}", cmd.written));
                self.end_turn();
            }
            _ => self.give_up(),
        }
    }

    /// The rest of the turn was written for another screen.
    fn end_turn(&self) {
        self.turned.borrow_mut().refused = true;
        self.halt.end_turn();
    }

    fn give_up(&self) {
        self.stop("command failed or denied");
    }
}
