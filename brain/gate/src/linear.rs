//! Patterns on the engine that never gives up.
//!
//! `regex` searches in linear time and cannot fail, so a rule on it needs no
//! answer for a search that was cut short. It has no look-around: `\b` is
//! written as the character before or after the word.

use std::sync::LazyLock;

use freefall_text::pattern::{Flags, translate};
use regex::Regex;

/// `\b` before a word character.
pub(crate) const BEFORE: &str = r"(?:\A|[^\w])";
/// `\b` after a word character.
pub(crate) const AFTER: &str = r"(?:[^\w]|\Z)";

pub(crate) const EXACT: Flags = Flags {
    ignore_case: false,
    multiline: false,
    verbose: false,
    dotall: false,
};
pub(crate) const IGNORE_CASE: Flags = Flags {
    ignore_case: true,
    ..EXACT
};

/// `pattern` is a constant of this crate.
pub(crate) fn compile(pattern: &str, flags: Flags) -> Regex {
    Regex::new(&translate(pattern, flags)).expect("the pattern is a constant")
}

/// What `\w` matches.
pub(crate) fn is_word(c: char) -> bool {
    static WORD: LazyLock<Regex> = LazyLock::new(|| compile(r"\w", EXACT));
    WORD.is_match(c.encode_utf8(&mut [0; 4]))
}
