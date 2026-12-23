//! What a line of Claude Code's output says.

use freefall_kernel::{ModelError, StreamTiming};
use freefall_text::text::prefix;
use serde_json::Value;

use crate::anthropic::{self, Said};

pub const SIGN_IN_HINT: &str = "Run `claude` once in Terminal and sign in with your Claude account.";
/// What it says when nobody is signed in, or no longer. Whole phrases: "auth" is
/// in "unknown certificate authority" too, and some networks want a "sign in".
const SIGNED_OUT: [&str; 5] = [
    "not logged in",
    "run /login",
    "run `claude auth login`",
    "failed to authenticate: ",
    "failed to authenticate. api error: 401",
];
const MAX_ERROR: usize = 300;

#[derive(Debug, PartialEq)]
pub enum Event {
    /// A turn begins, with every tool off.
    Started,
    /// The model's message does.
    Begins,
    Text(String),
    /// The model's message is complete. Only bookkeeping follows.
    Answered,
    /// The turn is over, and how it went.
    Over(Result<(), ModelError>),
    Other,
}

/// An error here is a process that is not locked down, or that makes no
/// sense: it takes no other turn.
pub fn read(line: &Value, timing: &StreamTiming) -> Result<Event, ModelError> {
    match line["type"].as_str() {
        Some("system") if line["subtype"] == "init" => {
            if is_on(&line["tools"]) || is_on(&line["mcp_servers"]) {
                return Err(ModelError::other(
                    "Claude Code started with tools or MCP servers on; refusing to plan",
                ));
            }
            Ok(Event::Started)
        }
        Some("stream_event") => {
            let event = &line["event"];
            if event["content_block"]["type"] == "tool_use" {
                return Err(ModelError::other("Claude Code tried to use a tool; the step stops"));
            }
            Ok(match anthropic::read(event, timing)? {
                Said::Text(text) => Event::Text(text),
                Said::End => Event::Answered,
                Said::Nothing if event["type"] == "message_start" => Event::Begins,
                Said::Nothing => Event::Other,
            })
        }
        Some("result") if line["is_error"] == true => Ok(Event::Over(Err(result_error(line)))),
        Some("result") => Ok(Event::Over(Ok(()))),
        _ => Ok(Event::Other),
    }
}

/// Anything but nothing, `false` or an empty list.
fn is_on(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Array(items) => !items.is_empty(),
        _ => true,
    }
}

fn result_error(line: &Value) -> ModelError {
    let text = ["result", "subtype"]
        .iter()
        .find_map(|k| line[*k].as_str().filter(|t| !t.is_empty()));
    let text = text.unwrap_or("error");
    not_signed_in(text).unwrap_or_else(|| ModelError::other(format!("Claude Code error: {}", prefix(text, MAX_ERROR))))
}

/// Why its output ended without an answer, by what it wrote on its error
/// output.
pub fn exit_error(why: &str) -> ModelError {
    not_signed_in(why).unwrap_or_else(|| {
        let mut message = "Claude Code ended without an answer".to_owned();
        if !why.is_empty() {
            message += ": ";
            message += prefix(why, MAX_ERROR);
        }
        ModelError::other(message)
    })
}

fn not_signed_in(text: &str) -> Option<ModelError> {
    let text = text.to_lowercase();
    SIGNED_OUT
        .iter()
        .any(|phrase| text.contains(phrase))
        .then(|| ModelError::other(format!("Claude Code is not signed in. {SIGN_IN_HINT}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What the user reads when a turn ends with these words, and when the
    /// program does.
    fn shown(said: &str) -> [String; 2] {
        let line = json!({"type": "result", "is_error": true, "result": said});
        let Ok(Event::Over(Err(over))) = read(&line, &StreamTiming::start()) else {
            panic!("{said} is no error");
        };
        [over, exit_error(said)].map(|error| error.to_string())
    }

    /// In the words of Claude Code 2.1.356, and in older ones.
    #[test]
    fn whoever_is_not_signed_in_hears_what_to_do() {
        for said in [
            "Not logged in · Please run /login",
            "Not logged in. Run claude auth login to authenticate.",
            "Login expired · Please run /login",
            "OAuth token revoked · Please run /login",
            "Session expired. Please run /login to sign in again.",
            "Invalid API key · Please run /login",
            "Your sign-in was not accepted. Run `claude auth login` (or /login in a local session), then try again.",
            "Failed to authenticate: OAuth session expired and could not be refreshed",
            "Failed to authenticate. API Error: 401 Invalid authentication credentials",
        ] {
            let what_to_do = format!("Claude Code is not signed in. {SIGN_IN_HINT}");
            assert_eq!(shown(said), [what_to_do.clone(), what_to_do], "{said}");
        }
    }

    /// To sign in again would not help, and would hide what is wrong.
    #[test]
    fn a_problem_of_another_kind_keeps_its_own_words() {
        for said in [
            "Unable to connect to API: unknown certificate authority",
            "Unable to connect to API: sign in to network or proxy.",
            "HTTP/1.1 407 Proxy Authentication Required",
            "Failed to authenticate. API Error: 403 Forbidden",
            "Failed to refresh OAuth token: another Claude Code process is refreshing it",
            "Failed to refresh OAuth token: can't save to the Keychain. Otherwise, retry, then `claude auth login`",
        ] {
            let kept =
                ["Claude Code error", "Claude Code ended without an answer"].map(|what| format!("{what}: {said}"));
            assert_eq!(shown(said), kept);
        }
    }
}
