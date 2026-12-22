//! The port for the run log.

use serde_json::Value;

/// Keeps what happened, for whoever looks into a run later. It stays on this
/// computer; the user's memory and app notes are never in it.
pub trait Journal {
    fn note(&self, what: &'static str, details: Value);
}

/// Nobody keeps a log.
impl Journal for () {
    fn note(&self, _: &'static str, _: Value) {}
}
