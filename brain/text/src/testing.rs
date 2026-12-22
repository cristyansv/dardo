//! The recorded readings of `tests/fixtures/unicode.json`.

use std::sync::LazyLock;

use serde_json::Value;

pub static FIXTURE: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../tests/fixtures/unicode.json")).unwrap());

pub fn every_character() -> String {
    ('\0'..=char::MAX).collect()
}

/// The characters in the ranges under these keys.
pub fn recorded(keys: &[&str]) -> String {
    let ranges = keys.iter().fold(&*FIXTURE, |value, key| &value[key]);
    let end = |range: &Value, i: usize| range[i].as_u64().unwrap() as u32;
    ranges
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|range| end(range, 0)..=end(range, 1))
        .filter_map(char::from_u32)
        .collect()
}
