//! The port for the run log.

use std::sync::LazyLock;

use freefall_text::pattern::{Flags, Pattern, group};
use serde_json::Value;

/// Keeps what happened, for whoever looks into a run later. It stays on this
/// computer; the user's memory and app notes are never in it, and what was
/// typed and the names of their tabs are taken out of it: see [`untyped`].
pub trait Journal {
    fn note(&self, what: &'static str, details: Value);
}

/// Nobody keeps a log.
impl Journal for () {
    fn note(&self, _: &'static str, _: Value) {}
}

/// Words to keep, without the text of a line that types, which can be a
/// password, and [without the names](without_tabs) of tabs.
pub fn untyped(words: &str) -> String {
    static TYPES: LazyLock<Pattern> = LazyLock::new(|| {
        let flags = Flags {
            ignore_case: true,
            ..Flags::default()
        };
        Pattern::new(r"\b(?:type|write)\b.*", flags)
    });
    TYPES.replace(&without_tabs(words), |_| "type [redacted]".into())
}

/// When no tab has a name, the app lists those that are there: for the model
/// that chooses among them, and for nobody else.
pub fn without_tabs(words: &str) -> String {
    static LISTED: LazyLock<Pattern> = LazyLock::new(|| {
        let flags = Flags {
            multiline: true,
            ..Flags::default()
        };
        Pattern::new(r"\bno_tab: .*?(\)?)$", flags)
    });
    LISTED.replace(words, |found| format!("no_tab{}", group(found, 1)))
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
            (
                "tab \"Ana\" (error: no_tab: Mail: \"The divorce (2)\")\npress a",
                "tab \"Ana\" (error: no_tab)\npress a",
            ),
        ] {
            assert_eq!(untyped(words), kept);
        }
    }
}
