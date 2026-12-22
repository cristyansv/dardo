//! JSON with words around it, as programs print it.

use serde_json::{Deserializer, Value};

/// The first object in `text`, and what stands before it.
pub fn json_in(text: &str) -> Option<(&str, Value)> {
    let (before, object) = text.split_at(text.find('{')?);
    let value = Deserializer::from_str(object).into_iter().next()?.ok()?;
    Some((before, value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_object_between_other_words() {
        assert_eq!(
            json_in("a note\n{\"a\": 1} and more"),
            Some(("a note\n", json!({"a": 1})))
        );
        for text in ["", "no object", "{\"cut\": ", "}{"] {
            assert_eq!(json_in(text), None, "{text}");
        }
    }
}
