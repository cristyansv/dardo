//! What the tests of this crate share.

use freefall_lines::commands::quote;
use freefall_lines::{Command, Elements, Parsed, parse_line};
use serde_json::{Value, json};

fn parse(text: &str, elements: Option<&Elements>) -> Command {
    match parse_line(text, None, None, 0, elements, false) {
        Some(Parsed::Command(cmd)) => cmd,
        other => panic!("{text:?} is not a line: {other:?}"),
    }
}

pub fn line(text: &str) -> Command {
    parse(text, None)
}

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
    let mut cmd = line("type \"x\"");
    cmd.args.insert("text".into(), json!(text));
    cmd.raw = format!("type {}", quote(text));
    cmd
}

/// A line that names element #1 of a table that holds only `el`.
pub fn line_on(text: &str, el: &Value) -> Command {
    let elements = Elements {
        table: json!("t"),
        items: [(1, el.clone())].into(),
    };
    parse(text, Some(&elements))
}
