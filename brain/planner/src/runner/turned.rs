//! What the lines of a turn did.

use freefall_lines::{Command, Verb};

use crate::strokes::StrokeLimit;

/// What the lines of a turn did.
#[derive(Debug, Default)]
pub struct Turned {
    /// The model told the user something.
    told: bool,
    /// It wrote a line that does more than to talk or to take notes, whether
    /// that one ran or not.
    worked: bool,
    pub(super) strokes: StrokeLimit,
    /// A line could not run, and the lines after it were written as if it had.
    pub(super) refused: bool,
    /// A line that changes something ran.
    pub acted: bool,
    /// Some line was not refused.
    pub ran: bool,
    pub inspected: bool,
    /// The model wrote `done`, with this summary.
    pub done: Option<String>,
}

impl Turned {
    pub(super) fn wrote(&mut self, cmd: &Command) {
        match cmd.verb {
            Verb::Say(_) => self.told = true,
            Verb::Note(_) | Verb::Task(_) => {}
            _ => self.worked = true,
        }
    }

    /// It only talked: the model needs the user.
    pub fn asks(&self) -> bool {
        self.told && !self.worked
    }

    /// It acted, and none of its lines was left out.
    pub fn is_whole(&self) -> bool {
        self.acted && !self.refused && !self.strokes.is_capped()
    }
}
