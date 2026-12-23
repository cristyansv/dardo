//! What the app hears from its session.

use std::time::Duration;

use freefall_eyes::Hold;
use freefall_hands::Refusal;
use freefall_lines::Command;
use freefall_protocol::brain::{
    ClockReport, InkShape, LiveActivity, LiveState, LiveTranscript, Order, PlanUpdated, Tokens,
};
use freefall_protocol::{ErrorEvent, Label, TaskUpdated};
use freefall_system::{Facts, Handle, Mapping, Point, Rect};
use tokio::sync::oneshot;

use crate::tasks::Step;

pub enum Told {
    Label(Label),
    Task(TaskUpdated),
    /// The parts of what the user asked for, and how many are done.
    ToDo(PlanUpdated),
    /// A line has run, or was refused.
    Step(Step),
    Clock(ClockReport),
    /// Something they asked for is over, and this came of it.
    Order(Order),
    Says(String),
    Error(ErrorEvent),
    /// Why a line was refused, for the user alone: it may name another app.
    Blocked(String),
    /// May the agent do this? The session waits for its answer, and the brain
    /// for so long. `by_itself`: it does, unless the user says no.
    Asks {
        about: String,
        by_itself: bool,
        within: Duration,
    },
    /// Nobody waits for the answer any more.
    NeverMind,
    /// The agent would act there, and it is being checked whether it may.
    Plans(Point),
    /// It does not. Why, when the user should know.
    GivesUp(Option<String>),
    Acts(Point),
    /// It has written this into an app.
    Types(String),
    Shows(Box<Showing>),
    /// Where the brain looked, and for how long to show it.
    Looked(InkShape, Rect, Duration),
    /// What the brain sees, each time that changes.
    Sees(Sees),
    Live(LiveState),
    Heard(LiveTranscript),
    Talks(LiveActivity),
    /// Of the model, at 24 kHz.
    Voice(Vec<i16>),
    /// What the models have read and written today.
    Tokens(Tokens),
    /// The brain is gone.
    Ended,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sees {
    Screen,
    /// Nothing, until what must not leave the Mac is gone.
    Hidden(Hold),
    /// `again`: trying once more may work.
    Lost {
        why: String,
        again: bool,
    },
}

/// Something the agent shows the user. The brain waits until it is there.
pub struct Showing {
    pub line: Command,
    pub on: On,
    pub done: oneshot::Sender<Result<(), Refusal>>,
}

pub struct On {
    /// The picture that the numbers of the line are about.
    pub picture: Option<Mapping>,
    pub element: Option<(Handle, Facts)>,
}
