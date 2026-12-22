//! What the agent does by itself after a while, unless the user says no.

use crate::wait::Wait;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Notice {
    /// "Send “I’ll be late” to Ana".
    pub about: String,
    /// How to say no: "Say “cancel” to stop".
    pub stops: String,
    /// It stands still while somebody talks.
    pub wait: Wait,
}
