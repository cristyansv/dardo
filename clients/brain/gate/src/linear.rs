//! Python patterns on the engine that never gives up.
//!
//! `regex` searches in linear time and cannot fail, so a rule on it needs no
//! answer for a search that was cut short. It has no look-around: Python's
//! `\b` is written as the character before or after the word.

use freefall_pycompat::pattern::{Flags, translate};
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
