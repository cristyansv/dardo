//! What a line does that cannot be taken back.

use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effect {
    /// It also publishes, submits a form or runs what is written in a terminal.
    Sends,
    Deletes,
    Pays,
    /// It types a password, or sends one.
    SignsIn,
    /// A list or a plan.
    Leaves,
    /// An app, a window or a tab, and what was not saved there is lost.
    Closes,
}

pub type Effects = BTreeSet<Effect>;
