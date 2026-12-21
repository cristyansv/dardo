//! What the gate says about one line.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
}
