//! A question that waits for a while. Nobody answering means no.

use std::time::{Duration, Instant};

use crate::wait::Wait;

/// No yes counts before that: a click or a key already on its way cannot
/// answer a question that just came up.
const SETTLES: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Question {
    /// What the agent wants to do: "Press Send".
    pub about: String,
    /// It stands still while the pointer is over it.
    pub wait: Wait,
}

impl Question {
    pub fn takes_yes(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.wait.since) >= SETTLES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_yes_takes_half_a_second() {
        let start = Instant::now();
        let question = Question {
            about: "Press Send".into(),
            wait: Wait::new(Duration::from_secs(10), start),
        };
        assert!(!question.takes_yes(start + Duration::from_millis(499)));
        assert!(question.takes_yes(start + Duration::from_millis(500)));
    }
}
