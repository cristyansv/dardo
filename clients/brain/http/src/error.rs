//! What went wrong with a request, in words that are safe to show.

use std::fmt;

use freefall_kernel::decider::DecideError;
use freefall_kernel::model::{Cause, ModelError};
use freefall_kernel::redact::redact_provider_text;
use freefall_kernel::speech::SpeechError;
use serde_json::Value;

/// A provider's error body is shown up to here.
const MAX_ERROR_CHARS: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Problem {
    Status {
        code: u16,
        retry_after: Option<f64>,
    },
    TimedOut,
    /// No server answered at the address.
    Unreachable,
    /// The connection broke.
    Network,
    /// The server answered with something that is not what was asked for.
    Unusable,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HttpError {
    pub problem: Problem,
    message: String,
}

impl HttpError {
    pub fn new(problem: Problem, message: impl Into<String>) -> HttpError {
        HttpError {
            problem,
            message: message.into(),
        }
    }

    pub(crate) fn status(host: &str, code: u16, retry_after: Option<f64>, body: &[u8]) -> HttpError {
        let message = format!("HTTP {code} from {host}: {}", error_text(body));
        HttpError::new(Problem::Status { code, retry_after }, message)
    }

    pub(crate) fn transport(host: &str, e: &reqwest::Error) -> HttpError {
        let (problem, what) = if e.is_timeout() {
            (Problem::TimedOut, "did not answer in time")
        } else if e.is_connect() {
            (Problem::Unreachable, "could not be reached")
        } else {
            (Problem::Network, "closed the connection")
        };
        HttpError::new(problem, format!("{host} {what}"))
    }

    /// Say more after the message, such as what to change.
    pub fn with_hint(mut self, hint: &str) -> HttpError {
        self.message.push_str(hint);
        self
    }

    pub fn code(&self) -> Option<u16> {
        match self.problem {
            Problem::Status { code, .. } => Some(code),
            _ => None,
        }
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HttpError {}

impl From<HttpError> for ModelError {
    fn from(e: HttpError) -> ModelError {
        let cause = match e.problem {
            Problem::Status { code, retry_after } => Cause::Status { code, retry_after },
            Problem::TimedOut => Cause::TimedOut,
            Problem::Unreachable | Problem::Network => Cause::Network,
            Problem::Unusable => Cause::Other,
        };
        ModelError::new(cause, e.message)
    }
}

impl From<HttpError> for DecideError {
    fn from(e: HttpError) -> DecideError {
        match e.problem {
            Problem::Status { .. } | Problem::Unusable => DecideError::Malformed(e.message),
            Problem::TimedOut | Problem::Unreachable | Problem::Network => DecideError::Unreachable(e.message),
        }
    }
}

impl From<HttpError> for SpeechError {
    fn from(e: HttpError) -> SpeechError {
        match e.problem {
            Problem::Status { code, .. } => SpeechError::Status(code),
            Problem::TimedOut => SpeechError::TimedOut,
            Problem::Unreachable => SpeechError::Unreachable,
            Problem::Network => SpeechError::Network,
            Problem::Unusable => SpeechError::Other(e.message),
        }
    }
}

/// Only the message of an error body, with credentials scrubbed. Account ids
/// and other echoed fields are dropped; the error code is kept.
pub fn error_text(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let text = serde_json::from_str::<Value>(&text)
        .ok()
        .map_or_else(|| text.into_owned(), |v| message_in(&v));
    // Scrubbed before it is cut, so a key is never left half visible.
    redact_provider_text(&text).chars().take(MAX_ERROR_CHARS).collect()
}

fn message_in(body: &Value) -> String {
    let inner = |v: &Value| v.get("error").unwrap_or(v).clone();
    let mut error = inner(body);
    if let Some(first) = error.get(0).filter(|v| v.is_object()) {
        error = inner(first);
    }
    let Value::Object(fields) = &error else {
        return plain(&error);
    };
    let filled = |name: &str| {
        fields
            .get(name)
            .filter(|v| !matches!(v, Value::Null) && v.as_str() != Some(""))
    };
    let text = ["message", "type", "status"]
        .iter()
        .find_map(|n| filled(n))
        .map_or_else(|| error.to_string(), plain);
    match filled("code").or_else(|| filled("status")) {
        // After the message: "invalid_api_key: Incorrect..." would read as a
        // labelled key and lose a word.
        Some(code) if (code.is_string() || code.is_i64()) && !text.contains(&plain(code)) => {
            format!("{text} ({})", plain(code))
        }
        _ => text,
    }
}

fn plain(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_message_and_the_code_and_drops_the_rest() {
        for (body, text) in [
            (
                r#"{"error": {"message": "quota", "code": "rate_limited", "account": "acct"}}"#,
                "quota (rate_limited)",
            ),
            (
                r#"[{"error": {"message": "model not found", "status": "NOT_FOUND"}}]"#,
                "model not found (NOT_FOUND)",
            ),
            (
                r#"{"error": {"message": "HTTP 404 again", "code": 404}}"#,
                "HTTP 404 again",
            ),
            (r#"{"error": "plain words"}"#, "plain words"),
            (r#"{"message": "", "type": "overloaded"}"#, "overloaded"),
            ("<html>busy</html>", "<html>busy</html>"),
        ] {
            assert_eq!(error_text(body.as_bytes()), text, "{body}");
        }
    }

    #[test]
    fn scrubs_an_echoed_key_before_cutting() {
        let key = format!("sk-{}", "a1B2".repeat(8));
        let body = format!(
            r#"{{"error": {{"message": "{}Incorrect API key {key}"}}}}"#,
            "x ".repeat(190)
        );
        let text = error_text(body.as_bytes());
        assert!(!text.contains("a1B2") && text.chars().count() <= 400, "{text}");
    }

    #[test]
    fn each_port_gets_its_own_words() {
        let e = HttpError::status("api.example", 429, Some(2.0), b"{}");
        assert_eq!(ModelError::from(e.clone()).blip_delay(), Some(2.0));
        assert_eq!(SpeechError::from(e.clone()), SpeechError::Status(429));
        assert!(matches!(DecideError::from(e), DecideError::Malformed(_)));
        let e = HttpError::new(Problem::Unreachable, "api.example could not be reached");
        assert!(matches!(DecideError::from(e.clone()), DecideError::Unreachable(_)));
        assert_eq!(SpeechError::from(e), SpeechError::Unreachable);
    }
}
