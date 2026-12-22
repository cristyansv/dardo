//! What the gate says about one line.

use std::sync::Arc;

use freefall_lines::Element;

use crate::question;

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
}

impl Verdict {
    fn new(action: Action, reason: impl Into<String>) -> Verdict {
        Verdict {
            action,
            reason: reason.into(),
            risk: None,
            backend: String::new(),
            decision_ms: None,
            fast: false,
            target: None,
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

    /// The app's name for what the line acts on, in quotes: `"Send"`.
    pub fn on(&self) -> Option<String> {
        self.target.as_deref().map(question::name)
    }

    /// `other` when it is stricter, with what judged this one.
    pub(crate) fn or_stricter(self, other: Option<Verdict>) -> Verdict {
        match other {
            Some(other) if other.action > self.action => Verdict {
                action: other.action,
                reason: other.reason,
                fast: false,
                ..self
            },
            _ => self,
        }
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
}
