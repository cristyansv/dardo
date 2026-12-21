//! What went wrong inside Codex, in plain words.

use std::sync::LazyLock;

use freefall_kernel::ModelError;
use freefall_pycompat::text::prefix;
use regex::Regex;
use serde_json::Value;

use crate::json::json_in;

const MAX_ERROR: usize = 300;
const MAX_MODEL: usize = 80;

/// The model Freefall asked Codex for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Asked<'a> {
    Model(&'a str),
    /// None, so Codex uses the one in its own settings.
    Nothing,
    /// This request has nothing to do with a model.
    Unknown,
}

/// Codex often hands on the service's JSON body as its message. The message
/// inside is the readable part. A model that the user's plan does not have
/// gets a next step.
pub fn problem(what: &str, error: &Value, asked: Asked) -> ModelError {
    let raw = error["message"].as_str().filter(|m| !m.is_empty()).unwrap_or("unknown");
    let (text, code) = inner(raw).unwrap_or_else(|| (raw.to_owned(), String::new()));
    let hint = if code == "model_not_found" || is_about_the_model(raw) {
        next_step(asked)
    } else {
        String::new()
    };
    ModelError::other(format!("{what}: {}{hint}", prefix(&text, MAX_ERROR)))
}

/// The message and the code of the JSON body in `raw`, after any words
/// before it.
fn inner(raw: &str) -> Option<(String, String)> {
    let (before, body) = json_in(raw)?;
    let error = if body["error"].is_object() {
        &body["error"]
    } else {
        &body
    };
    let message = error["message"].as_str().map(str::trim).filter(|m| !m.is_empty())?;
    let before = before.trim_matches([' ', ':']);
    let text = if before.is_empty() {
        message.to_owned()
    } else {
        format!("{before}: {message}")
    };
    Some((text, error["code"].as_str().unwrap_or_default().to_owned()))
}

fn is_about_the_model(raw: &str) -> bool {
    static MODEL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("(?i)model_not_found|model is not supported|model[^.]{0,80}does not exist").expect("a constant")
    });
    MODEL.is_match(raw)
}

fn next_step(asked: Asked) -> String {
    match asked {
        Asked::Model(model) => format!(
            " Freefall asked Codex for \"{}\". Set the model to \"default\" so Codex picks one your ChatGPT plan includes.",
            prefix(model, MAX_MODEL)
        ),
        Asked::Nothing => {
            " Freefall asked for no model, so Codex used the model in its own settings (the \"model\" line in \
                           ~/.codex/config.toml). Remove that line or set a model your ChatGPT plan includes."
                .into()
        }
        Asked::Unknown => " Set the model to \"default\", and check the \"model\" line in ~/.codex/config.toml.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shown(message: Value, asked: Asked) -> String {
        problem("Codex error", &json!({"message": message}), asked).to_string()
    }

    #[test]
    fn a_model_the_plan_does_not_have_says_what_to_do() {
        let message = "The 'gpt-6.1-terra' model is not supported when using Codex with a ChatGPT account.";
        let body = json!({"type": "error", "error": {"message": message, "code": "model_not_found"}}).to_string();
        for (asked, hint) in [
            (Asked::Nothing, "Codex used the model in its own settings"),
            (
                Asked::Model("gpt-6.1-terra"),
                "Freefall asked Codex for \"gpt-6.1-terra\". Set the model to \"default\"",
            ),
        ] {
            let text = shown(json!(body), asked);
            assert!(
                text.starts_with(&format!("Codex error: {message} Freefall asked")) && text.contains(hint),
                "{text}"
            );
        }
        // Cut short it is no JSON: the raw text stays, and so does the hint.
        let text = shown(json!(body[..body.len() - 9]), Asked::Unknown);
        assert!(
            text.starts_with("Codex error: {\"error\"") && text.contains("Set the model to \"default\""),
            "{text}"
        );
    }

    #[test]
    fn plain_messages_stay_as_they_are() {
        for (message, expected) in [
            (json!("rate limited"), "Codex error: rate limited"),
            (json!(null), "Codex error: unknown"),
            (
                json!(r#"upstream 400: {"error":{"message":"bad"}}"#),
                "Codex error: upstream 400: bad",
            ),
            (json!(r#"{"detail":1}"#), r#"Codex error: {"detail":1}"#),
        ] {
            assert_eq!(shown(message, Asked::Nothing), expected);
        }
        let long = shown(json!("x".repeat(400)), Asked::Nothing);
        assert_eq!(long, format!("Codex error: {}", "x".repeat(300)));
    }
}
