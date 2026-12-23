//! What is on the card of a list: a line for each part of something, and how
//! far each of them is.

use std::time::{Duration, Instant};

use crate::life::Life;
use crate::touch::Touch;

/// How long it stays once all of it is done.
pub(crate) const DONE: Duration = Duration::from_secs(4);

/// How far one of them is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// It is none: it says what the others are about.
    Title,
    Done,
    /// The agent is at this one.
    Now,
    ToCome,
    /// The same, and they asked for it while the agent was at something else.
    Added,
}

/// One of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Step<'a> {
    pub says: &'a str,
    pub part: Part,
    /// How far it was before, and until when.
    pub was: Option<(Part, Instant)>,
}

/// As it is now.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct List<'a> {
    /// When it began, which tells it from the list after it.
    pub since: Instant,
    /// In their order. A title comes first.
    pub steps: Vec<Step<'a>>,
    /// It has only what they added to something shorter than a list. That is no
    /// card: it is as narrow as its words.
    pub is_short: bool,
    /// The agent acts now, and does not wait for the user.
    pub is_going_on: bool,
    pub life: Life,
    /// What the user does with the button that closes it.
    pub closes: Touch,
}

impl List<'_> {
    pub fn says(&self) -> impl Iterator<Item = &str> {
        self.steps.iter().map(|step| step.says)
    }
}
