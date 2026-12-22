//! What a line of Claude Code's output says.

use freefall_kernel::{ModelError, StreamTiming};
use freefall_pycompat::text::prefix;
use serde_json::Value;

use crate::anthropic::{self, Said};

pub const SIGN_IN_HINT: &str = "Run `claude` once in Terminal and sign in with your Claude account.";
/// Words of a message about a missing sign-in.
const SIGN_IN_WORDS: [&str; 6] = ["login", "logged in", "log in", "sign in", "signed in", "auth"];
const MAX_ERROR: usize = 300;

#[derive(Debug, PartialEq)]
pub enum Event {
    /// A turn begins, with every tool off.
    Started,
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
            if line["event"]["content_block"]["type"] == "tool_use" {
                return Err(ModelError::other("Claude Code tried to use a tool; the step stops"));
            }
            Ok(match anthropic::read(&line["event"], timing)? {
                Said::Text(text) => Event::Text(text),
                Said::End => Event::Answered,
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
    SIGN_IN_WORDS
        .iter()
        .any(|word| text.contains(word))
        .then(|| ModelError::other(format!("Claude Code is not signed in. {SIGN_IN_HINT}")))
}
