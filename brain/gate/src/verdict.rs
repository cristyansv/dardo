//! What the gate says about one line.

use std::sync::Arc;

use freefall_lines::{Element, quote};

use crate::effect::{Effect, Effects};
use crate::question::short;

const NAME_CHARS: usize = 60;

/// From the loosest to the strictest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Allow,
    /// Ask the user first.
    Confirm,
    Deny,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Allow => "allow",
            Action::Confirm => "confirm",
            Action::Deny => "deny",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub action: Action,
    /// Why, in words for the user and the model. Empty for a plain allow.
    pub reason: String,
    /// 0 to 1, when something usable judged it.
    pub risk: Option<f64>,
    /// What judged it, for logs. Empty when only a rule did.
    pub backend: String,
    pub decision_ms: Option<f64>,
    /// Allowed without asking the decider: the client must refuse the line
    /// when the field does not take keyboard focus (`AX_FOCUS_FAILED`).
    pub fast: bool,
    /// The element the line acts on, if anybody knows, and of two the one
    /// that made it ask.
    pub target: Option<Arc<Element>>,
    /// Of one that asks: what the user has to have asked for, so that it runs
    /// without a question. `None`: nothing they said is enough.
    pub does: Option<Effects>,
    /// Of one that asks: it does not go by itself, because it hides what it does.
    pub needs_yes: bool,
    /// They were asked or told what it does, and it may run.
    pub let_go: bool,
    /// It is there to send what is written, and that has to leave its field.
    pub sends: bool,
    /// What they said to the question, when it was neither a yes nor a no.
    pub instead: Option<String>,
    /// Of one that is denied: they asked for less than that. Only the model hears
    /// of it, and goes on without it.
    pub unasked: bool,
}

impl Verdict {
    /// It sends something, as far as anybody can tell.
    pub(crate) fn does_send(&self) -> bool {
        self.does.as_ref().is_some_and(|does| does.contains(&Effect::Sends))
    }

    fn new(action: Action, reason: impl Into<String>) -> Verdict {
        Verdict {
            action,
            reason: reason.into(),
            risk: None,
            backend: String::new(),
            decision_ms: None,
            fast: false,
            target: None,
            does: None,
            needs_yes: false,
            let_go: false,
            sends: false,
            instead: None,
            unasked: false,
        }
    }

    pub fn allow(reason: impl Into<String>) -> Verdict {
        Verdict::new(Action::Allow, reason)
    }

    pub fn confirm(reason: impl Into<String>) -> Verdict {
        Verdict::new(Action::Confirm, reason)
    }

    pub fn deny(reason: impl Into<String>) -> Verdict {
        Verdict::new(Action::Deny, reason)
    }

    /// It asks because of this.
    pub(crate) fn doing(self, does: impl IntoIterator<Item = Effect>) -> Verdict {
        Verdict {
            does: Some(does.into_iter().collect()),
            ..self
        }
    }

    pub(crate) fn needing_yes(self) -> Verdict {
        Verdict {
            needs_yes: true,
            ..self
        }
    }

    /// It does not run, and nobody is asked. `why`: for the model.
    pub(crate) fn unasked(self, why: &str) -> Verdict {
        Verdict {
            action: Action::Deny,
            reason: why.into(),
            unasked: true,
            ..self
        }
    }

    /// It asks no more. `why`: after the reason that it had to.
    pub(crate) fn let_through(self, why: &str) -> Verdict {
        Verdict {
            action: Action::Allow,
            reason: self.reason + why,
            ..self
        }
    }

    /// The app's name for what the line acts on, in quotes: `"Send"`.
    pub fn on(&self) -> Option<String> {
        self.target.as_deref().map(name)
    }

    /// `other` when it is stricter, with what judged this one. When both ask,
    /// it is about what each of them is about.
    pub(crate) fn or_stricter(self, other: Option<Verdict>) -> Verdict {
        match other {
            Some(other) if other.action > self.action => Verdict {
                action: other.action,
                reason: other.reason,
                does: other.does,
                needs_yes: other.needs_yes,
                fast: false,
                ..self
            },
            Some(other) if other.action == self.action => Verdict {
                does: self.does.zip(other.does).map(|(one, more)| &one | &more),
                needs_yes: self.needs_yes || other.needs_yes,
                ..self
            },
            _ => self,
        }
    }
}

/// `"OK" in "Delete Report 12?"`. One without a name by its kind.
fn name(element: &Element) -> String {
    let short = |text: &str| quote(&short(text, NAME_CHARS));
    let name = match element.name() {
        "" => format!("the {}", element.describe()),
        name => short(name),
    };
    match element.dialog.as_str() {
        "" => name,
        dialog => format!("{name} in {}", short(dialog)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_only_makes_a_verdict_stricter() {
        let scored = Verdict {
            risk: Some(0.2),
            backend: "vendor:model".into(),
            fast: true,
            ..Verdict::allow("low")
        };
        let asks = scored.clone().or_stricter(Some(Verdict::confirm("sends")));
        assert_eq!(
            (asks.action, asks.reason.as_str(), asks.fast),
            (Action::Confirm, "sends", false)
        );
        assert_eq!((asks.risk, asks.backend.as_str()), (Some(0.2), "vendor:model"));
        for other in [None, Some(Verdict::allow("rule"))] {
            assert_eq!(scored.clone().or_stricter(other), scored);
        }
        let denied = Verdict::deny("never").or_stricter(Some(Verdict::confirm("sends")));
        assert_eq!(denied, Verdict::deny("never"));
    }

    #[test]
    fn two_that_ask_are_about_both() {
        use Effect::{Closes, Sends};
        let sends = || Verdict::confirm("sends").doing([Sends]);
        let both = sends().or_stricter(Some(Verdict::confirm("closes").doing([Closes])));
        assert_eq!(both, Verdict::confirm("sends").doing([Sends, Closes]));
        let one = Verdict::allow("").or_stricter(Some(sends()));
        assert_eq!(one, sends());
        // Nothing that anybody says is enough for the other.
        let never = sends().or_stricter(Some(Verdict::confirm("starts another agent")));
        assert_eq!(never, Verdict::confirm("sends"));
    }
}
