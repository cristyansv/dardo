//! What somebody wants done, and how.

use freefall_gate::AskedFor;
use freefall_protocol::brain::Point;
use freefall_protocol::{Mode, Origin};

use crate::session::trace::Trace;

/// What somebody wants done.
pub struct Wanted {
    pub what: What,
    pub how: How,
    /// Where the user pointed when they said it.
    pub pointer: Option<Point>,
    /// What the user asked for, when the words of the task are not theirs.
    pub asked: Option<AskedFor>,
    /// The order of theirs that it is for.
    pub trace: Trace,
    /// What was done for it already and did not work, for the model.
    pub tried: Option<String>,
}

pub enum What {
    New {
        title: String,
        origin: Origin,
    },
    /// A task of the list, once more.
    Again(u64),
}

/// Not the way the session does it.
#[derive(Debug, Default)]
pub struct How {
    pub mode: Option<Mode>,
    pub model: Option<String>,
    pub decider: Option<String>,
}

impl Wanted {
    pub fn new(title: impl Into<String>, origin: Origin) -> Wanted {
        Wanted {
            what: What::New {
                title: title.into(),
                origin,
            },
            how: How::default(),
            pointer: None,
            asked: None,
            trace: Trace::default(),
            tried: None,
        }
    }

    pub fn again(task: u64) -> Wanted {
        Wanted {
            what: What::Again(task),
            how: How::default(),
            pointer: None,
            asked: None,
            trace: Trace::default(),
            tried: None,
        }
    }
}
