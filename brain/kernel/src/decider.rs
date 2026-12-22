//! The port for a decider: small, typed judgments from a fast backend.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
use serde_json::{Map, Value};

use crate::frame::Frame;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// Yes or no, answered as a probability.
    Predicate,
    /// One of these options.
    Choice(Vec<String>),
    /// 0 to `levels - 1`.
    Score { levels: u32 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub name: Cow<'static, str>,
    pub kind: Kind,
    pub instructions: Cow<'static, str>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Judgment {
    Probability(f64),
    Choice {
        choice: String,
        probabilities: BTreeMap<String, f64>,
        /// When the backend reports one.
        confidence: Option<f64>,
    },
    Score(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub name: String,
    pub judgment: Judgment,
    pub latency_ms: f64,
    pub backend: String,
}

impl Answer {
    pub fn probability(&self) -> Option<f64> {
        match self.judgment {
            Judgment::Probability(p) => Some(p),
            _ => None,
        }
    }

    pub fn score(&self) -> Option<f64> {
        match self.judgment {
            Judgment::Score(s) => Some(s),
            _ => None,
        }
    }

    pub fn choice(&self) -> Option<&str> {
        match &self.judgment {
            Judgment::Choice { choice, .. } => Some(choice),
            _ => None,
        }
    }
}

/// What the questions are about.
#[derive(Clone, Copy, Default)]
pub struct Observation<'a> {
    pub text: &'a str,
    pub images: &'a [Rc<Frame>],
    pub state: Option<&'a Map<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecideError {
    /// The backend answered with nothing usable: an error status, no JSON, a
    /// missing or out-of-range answer. This fails closed: the safety gate asks
    /// the user instead of falling back to the offline check. The message
    /// never holds the reply or the URL.
    Malformed(String),
    /// The backend could not be reached.
    Unreachable(String),
}

impl fmt::Display for DecideError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (DecideError::Malformed(m) | DecideError::Unreachable(m)) = self;
        f.write_str(m)
    }
}

impl std::error::Error for DecideError {}

pub trait Decider {
    fn name(&self) -> &str;

    /// It reads no images, so it cannot see what a pixel click hits: the
    /// safety gate never takes a score of it below the offline word check's.
    fn text_only(&self) -> bool {
        false
    }

    /// One answer per question, in order.
    fn decide<'a>(
        &'a self,
        questions: &'a [Question],
        about: Observation<'a>,
    ) -> LocalBoxFuture<'a, Result<Vec<Answer>, DecideError>>;
}

// The standard questions, worded in one place so every backend sees the same.

pub fn addressed_to_agent() -> Question {
    Question {
        name: "addressed_to_agent".into(),
        kind: Kind::Predicate,
        instructions: "Is this transcript chunk a request or instruction addressed to the computer assistant (as \
                       opposed to background talk, a phone call, or the user talking to someone else)?"
            .into(),
    }
}

pub fn target(options: Vec<String>) -> Question {
    Question {
        name: "target".into(),
        kind: Kind::Choice(options),
        instructions: "The user referred to something on screen (for example 'this' or 'that'). Which candidate \
                       element do they most likely mean?"
            .into(),
    }
}

pub fn step_done() -> Question {
    Question {
        name: "step_done".into(),
        kind: Kind::Predicate,
        instructions: "Looking at the latest screenshot, has the expected effect described in the text happened?"
            .into(),
    }
}

/// The options of [`shown`].
pub const SHOWN: &str = "yes";
pub const NOT_SHOWN: &str = "no";
pub const NOTHING_TO_SEE: &str = "not visible";

/// Does the screen prove what a task claims? An effect that leaves no trace is
/// no reason to do it again.
pub fn shown() -> Question {
    Question {
        name: "shown".into(),
        kind: Kind::Choice([SHOWN, NOT_SHOWN, NOTHING_TO_SEE].map(String::from).into()),
        instructions: "Looking at the latest screenshot, did the expected effect described in the text happen? 'yes': \
                       the screenshot shows it. 'no': the screenshot shows that it did not happen, or only in part. \
                       'not visible': such an effect leaves nothing to see here, whether it happened or not, for \
                       example copied text, a pressed button or a message that was sent."
            .into(),
    }
}

pub fn risk(levels: u32) -> Question {
    Question {
        name: "risk".into(),
        kind: Kind::Score { levels },
        instructions: "Is executing this computer action right now irreversible and high-risk? High only for: sending \
                       a message, email or post (pressing Send, or Return in a message box), deleting files or data, \
                       purchases and payments, entering a password or other credentials. Everything else is low, even \
                       when it changes something: opening, navigating, scrolling, typing into ordinary fields, editing \
                       a draft, saving, closing or quitting an app, dragging, copying, pasting."
            .into(),
    }
}

pub fn needs_replan() -> Question {
    Question {
        name: "needs_replan".into(),
        kind: Kind::Predicate,
        instructions: "Given the latest screenshot and the plan in the text, is the plan stale (the screen changed in \
                       a way that makes the remaining steps wrong, e.g. a dialog, error, login wall or a different \
                       app appeared)?"
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_reads_only_as_its_own_kind() {
        let a = Answer {
            name: "risk".into(),
            judgment: Judgment::Score(3.0),
            latency_ms: 0.0,
            backend: "local".into(),
        };
        assert_eq!((a.score(), a.probability(), a.choice()), (Some(3.0), None, None));
    }

    #[test]
    fn wording_is_one_line() {
        for q in [
            addressed_to_agent(),
            target(vec![]),
            step_done(),
            shown(),
            risk(5),
            needs_replan(),
        ] {
            assert!(
                !q.instructions.contains('\n') && !q.instructions.contains("  "),
                "{}",
                q.name
            );
        }
    }
}
