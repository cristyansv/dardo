//! The port for the run log.

use std::sync::LazyLock;

use freefall_text::pattern::{Flags, Pattern};
use serde_json::Value;

/// Keeps what happened, for whoever looks into a run later. It stays on this
/// computer; the user's memory and app notes are never in it, and what was
/// typed is taken out of it: see [`untyped`].
pub trait Journal {
    fn note(&self, what: &'static str, details: Value);
}

/// Nobody keeps a log.
impl Journal for () {
    fn note(&self, _: &'static str, _: Value) {}
}

/// Words to keep, without the text of a line that types: it can be a password.
pub fn untyped(words: &str) -> String {
    static TYPES: LazyLock<Pattern> = LazyLock::new(|| {
        let flags = Flags {
            ignore_case: true,
            ..Flags::default()
        };
        Pattern::new(r"\b(?:type|write)\b.*", flags)
    });
    TYPES.replace(words, |_| "type [redacted]".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_not_kept() {
        for (words, kept) in [
            ("type \"hunter2\"", "type [redacted]"),
            ("Type #3 \"say \\\"hunter2\\\" now\"", "type [redacted]"),
            ("write hunter2", "type [redacted]"),
            (
                "click 1 2\ntype \"hunter2\npress return",
                "click 1 2\ntype [redacted]\npress return",
            ),
            ("rejected \"type \\\"hunter2\": no end", "rejected \"type [redacted]"),
            ("open \"Typewriter\"", "open \"Typewriter\""),
        ] {
            assert_eq!(untyped(words), kept);
        }
    }
}
