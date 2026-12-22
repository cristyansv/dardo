//! What the tests of this crate share.

pub use freefall_lines::testing::{element, line, line_on};
use freefall_lines::{Command, Verb};
use serde_json::Value;

/// What the word checks must go on saying. `tables`: the words of each table.
/// `folds`: the letters that each one matches when case is ignored. `unseen`
/// and `lookalikes`: the characters that `reading` drops or takes for another.
/// `letters`: ranges of letters and their script. `readings`: a text and its
/// four readings. `texts`: a text and what it means, 1 for a risky one, 2 for a
/// mild one, 4 for a request, 8 for a name that backs out, 16 for the name of an
/// ordinary field and 32 for a sensitive one.
pub fn words() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/words.json")).unwrap()
}

/// `type "..."` of any text, line breaks included.
pub fn typed(text: &str) -> Command {
    Command::new(Verb::Type(text.into()))
}
