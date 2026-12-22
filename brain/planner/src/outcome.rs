//! How a run ended, and what the user reads about it.

use freefall_kernel::ModelError;
use freefall_kernel::model::Cause;
use freefall_kernel::redact::redact;

/// The longest message an overlay shows.
const MAX_CHARS: usize = 300;
/// Of what a server answered, and of the name of a model.
pub(crate) const MAX_CAUSE: usize = 200;
const MAX_MODEL: usize = 80;

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Done {
        /// The model's words. `None`: the screen showed the task complete
        /// before the model said so.
        summary: Option<String>,
    },
    /// The model needs an answer from the user first.
    Asked {
        question: String,
    },
    /// The model said done, and the screen does not show it.
    Unverified {
        claim: String,
        why: String,
    },
    OutOfTurns(u32),
    OutOfTime,
    /// The same actions kept repeating.
    Stuck(Vec<String>),
    /// By the user, or because a line failed or was denied.
    Stopped(String),
    Failed {
        why: String,
        /// The model whose call failed; `None` for any other failure.
        model: Option<String>,
        /// That model did not answer in time.
        late: bool,
    },
}

impl Outcome {
    /// For any reason but the model.
    pub fn failed(why: impl Into<String>) -> Outcome {
        Outcome::Failed {
            why: why.into(),
            model: None,
            late: false,
        }
    }

    /// The model did not answer. `tries`: said of the call, such as " after
    /// one retry".
    pub fn call_failed(model: &str, error: &ModelError, tries: &str) -> Outcome {
        let why = match error.next_step() {
            Some(step) => {
                let cause: String = error.to_string().chars().take(MAX_CAUSE).collect();
                format!("{step} (the model call failed{tries}: {cause})")
            }
            None => error.to_string(),
        };
        Outcome::Failed {
            why,
            model: Some(model.chars().take(MAX_MODEL).collect()),
            late: error.cause == Cause::TimedOut,
        }
    }

    /// For the journal.
    pub fn as_str(&self) -> &'static str {
        match self {
            Outcome::Done { .. } => "done",
            Outcome::Asked { .. } => "asked",
            Outcome::Unverified { .. } => "unverified",
            Outcome::OutOfTurns(_) => "max_turns",
            Outcome::OutOfTime => "timeout",
            Outcome::Stuck(_) => "stuck",
            Outcome::Stopped(_) => "stopped",
            Outcome::Failed { .. } => "error",
        }
    }

    /// The run, or the model, took too long.
    pub fn is_late(&self) -> bool {
        matches!(self, Outcome::OutOfTime | Outcome::Failed { late: true, .. })
    }

    /// What came of it, in the words of whoever ended it.
    pub fn words(&self) -> Option<&str> {
        let words = match self {
            Outcome::Done { summary } => summary.as_deref()?,
            Outcome::Asked { question: words } | Outcome::Unverified { claim: words, .. } | Outcome::Stopped(words) => {
                words
            }
            _ => return None,
        };
        Some(words).filter(|words| !words.is_empty())
    }

    /// What to tell the user about a task that did not end well: one line,
    /// without keys. `None`: it did.
    pub fn problem(&self) -> Option<String> {
        let because = |text: &str, why: &str| match why {
            "" => text.to_owned(),
            why => format!("{text}: {why}"),
        };
        let text = match self {
            Outcome::Done { .. } | Outcome::Asked { .. } => return None,
            Outcome::Failed {
                why,
                model: Some(model),
                ..
            } => because(&format!("Model call failed ({model})"), why),
            Outcome::Failed { why, model: None, .. } => because("Task failed", why),
            Outcome::OutOfTurns(1) => "Stopped after 1 turn without finishing".into(),
            Outcome::OutOfTurns(n) => format!("Stopped after {n} turns without finishing"),
            Outcome::OutOfTime => "Task exceeded its time limit".into(),
            // The actions can hold what the model typed, so they are not shown.
            Outcome::Stuck(_) => "Stopped: the same actions kept repeating without progress".into(),
            Outcome::Stopped(why) => because("Task stopped", why),
            Outcome::Unverified { why, .. } => because("Task ended without verification", why),
        };
        let line = redact(&text).split_whitespace().collect::<Vec<_>>().join(" ");
        Some(line.chars().take(MAX_CHARS).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_in_plain_words_what_went_wrong() {
        let failed = |why: &str, model: Option<&str>| Outcome::Failed {
            why: why.into(),
            model: model.map(Into::into),
            late: false,
        };
        for (outcome, text) in [
            (failed("the  line\nbroke", None), "Task failed: the line broke"),
            (failed("busy", Some("openai:x")), "Model call failed (openai:x): busy"),
            (failed("", None), "Task failed"),
            (Outcome::OutOfTurns(1), "Stopped after 1 turn without finishing"),
            (Outcome::OutOfTurns(6), "Stopped after 6 turns without finishing"),
            (Outcome::Stopped("you said stop".into()), "Task stopped: you said stop"),
            (
                Outcome::Unverified {
                    claim: "sent it".into(),
                    why: "no turns left".into(),
                },
                "Task ended without verification: no turns left",
            ),
        ] {
            assert_eq!(outcome.problem().as_deref(), Some(text));
        }
        assert_eq!(Outcome::Done { summary: None }.problem(), None);
        let slow = Outcome::Failed {
            why: "no answer".into(),
            model: Some("ollama:x".into()),
            late: true,
        };
        assert!(slow.is_late() && Outcome::OutOfTime.is_late() && !failed("busy", Some("m")).is_late());
        assert!(
            !Outcome::Stuck(vec!["press #7 \"private\"".into()])
                .problem()
                .unwrap()
                .contains("private")
        );
        assert_eq!(
            failed(&"é".repeat(500), None).problem().unwrap().chars().count(),
            MAX_CHARS
        );
    }
}
