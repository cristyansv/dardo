//! What the agent does by itself in a moment, unless the user says no.

use std::time::Instant;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Notice {
    /// "Send “I’ll be late” to Ana".
    pub about: String,
    /// How to say no: "Say “cancel” to stop".
    pub stops: String,
    pub since: Instant,
}
