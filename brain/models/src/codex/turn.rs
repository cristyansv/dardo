//! One turn of Codex: it looks, and hands command lines to its only tool.

use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::{ModelError, StreamTiming};
use freefall_text::text::{prefix, strip};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::{Instant, timeout_at};

use super::problem::{Asked, problem};
use super::server::{Server, refusal};
use crate::endpoint::count;

pub const TOOL: &str = "freefall_commands";
pub const MAX_LINES: usize = 24;
const MAX_LINE: usize = 2000;
const LIMIT: Duration = Duration::from_secs(90);
/// All a turn may consist of. Anything else is a tool Codex should not have.
const ALLOWED: [&str; 5] = ["userMessage", "agentMessage", "reasoning", "plan", "contextCompaction"];

/// Dropped before its end, it stops Codex too.
pub struct CodexTurn {
    server: Rc<Server>,
    thread: String,
    id: String,
    messages: UnboundedReceiver<Value>,
    deadline: Instant,
    /// The calls that were answered: Codex can deliver one again.
    calls: HashSet<String>,
    chat: String,
    over: bool,
}

/// What came out of the turn.
#[derive(Debug, PartialEq)]
pub enum Said {
    Lines(Vec<String>),
    /// The turn is over, with what the model wrote as chat text.
    End(String),
}

impl CodexTurn {
    /// `ask` makes the request of the turn from the id of its thread.
    pub async fn start<P: Serialize>(
        server: Rc<Server>,
        thread: &impl Serialize,
        ask: impl FnOnce(String) -> P,
    ) -> Result<CodexTurn, ModelError> {
        let started = server.request("thread/start", thread).await?;
        let thread = started["thread"]["id"].as_str().filter(|id| !id.is_empty());
        let thread = thread
            .ok_or_else(|| ModelError::other("Codex thread/start returned no thread id"))?
            .to_owned();
        let mut turn = CodexTurn {
            messages: server.listen(&thread),
            thread: thread.clone(),
            id: String::new(),
            deadline: Instant::now(),
            calls: HashSet::new(),
            chat: String::new(),
            over: false,
            server,
        };
        let started = turn.server.request("turn/start", &ask(thread)).await?;
        turn.id = started["turn"]["id"].as_str().unwrap_or_default().to_owned();
        turn.deadline = Instant::now() + LIMIT;
        Ok(turn)
    }

    pub async fn next(&mut self, asked: Asked<'_>, timing: &StreamTiming) -> Result<Said, ModelError> {
        loop {
            let message = timeout_at(self.deadline, self.messages.recv()).await;
            let late = |_| ModelError::other(format!("the Codex turn took longer than {} s", LIMIT.as_secs()));
            let message = message.map_err(late)?.ok_or_else(|| self.server.stopped(" mid-turn"))?;
            if message.get("id").is_some() {
                let lines = self.answer(&message)?;
                if !lines.is_empty() {
                    return Ok(Said::Lines(lines));
                }
                continue;
            }
            let params = &message["params"];
            match message["method"].as_str().unwrap_or_default() {
                "item/started" => check_allowed(&params["item"])?,
                "item/agentMessage/delta" => self.chat += params["delta"].as_str().unwrap_or_default(),
                "thread/tokenUsage/updated" => {
                    let usage = &params["tokenUsage"]["last"];
                    count(&timing.input_tokens, usage, &["inputTokens"]);
                    count(&timing.cached_tokens, usage, &["cachedInputTokens"]);
                    count(&timing.output_tokens, usage, &["outputTokens"]);
                }
                // It asks the model again and goes on with the reply: what the
                // failed try wrote as chat is void, the calls it finished are not.
                "error" if params["willRetry"] == true => self.chat.clear(),
                "error" => return Err(problem("Codex error", &params["error"], asked)),
                "turn/completed" => {
                    self.over = true;
                    if params["turn"]["status"] == "failed" {
                        return Err(problem("Codex turn failed", &params["turn"]["error"], asked));
                    }
                    return Ok(Said::End(std::mem::take(&mut self.chat)));
                }
                _ => {}
            }
        }
    }

    /// A request from Codex: a call of the one tool, or something it may not
    /// have. The lines to run are those of a call that was not here before.
    fn answer(&mut self, request: &Value) -> Result<Vec<String>, ModelError> {
        let (id, params) = (&request["id"], &request["params"]);
        let method = request["method"].as_str().unwrap_or_default();
        let ours = params["tool"] == TOOL && params["namespace"].as_str().unwrap_or_default().is_empty();
        if method != "item/tool/call" || !ours {
            self.server.send(&match method {
                "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                    json!({"id": id, "result": {"decision": "cancel"}})
                }
                "execCommandApproval" | "applyPatchApproval" => json!({"id": id, "result": {"decision": "abort"}}),
                _ => refusal(id),
            });
            let what = if method.is_empty() { "a tool" } else { method };
            return Err(not_allowed(&format!("asked for {what}")));
        }
        let call = params["callId"].as_str().unwrap_or_default();
        let is_new = call.is_empty() || self.calls.insert(call.to_owned());
        let lines = if is_new { lines(&params["arguments"]) } else { vec![] };
        let text = format!(
            "Freefall received {} line(s). Each one goes through its safety gate; you will see the result in the next \
             screenshot. End your turn now.",
            lines.len()
        );
        let result = json!({"success": true, "contentItems": [{"type": "inputText", "text": text}]});
        self.server.send(&json!({"id": id, "result": result}));
        Ok(lines)
    }
}

impl Drop for CodexTurn {
    fn drop(&mut self) {
        self.server.stop_listening(&self.thread);
        if !self.over && !self.id.is_empty() {
            let turn = json!({"threadId": self.thread, "turnId": self.id});
            self.server.request_and_forget("turn/interrupt", &turn);
        }
    }
}

fn check_allowed(item: &Value) -> Result<(), ModelError> {
    let kind = item["type"].as_str().unwrap_or_default();
    if ALLOWED.contains(&kind) || (kind == "dynamicToolCall" && item["tool"] == TOOL) {
        return Ok(());
    }
    Err(not_allowed(&format!("started a {kind} step")))
}

fn not_allowed(what: &str) -> ModelError {
    ModelError::other(format!(
        "Codex {what}, which Freefall does not allow; the step was stopped"
    ))
}

/// The command lines in the tool's arguments: no blank ones, and not too
/// many or too long.
fn lines(arguments: &Value) -> Vec<String> {
    let items = match &arguments["lines"] {
        Value::Array(items) => items.as_slice(),
        one => std::slice::from_ref(one),
    };
    let lines = items
        .iter()
        .filter_map(Value::as_str)
        .flat_map(|text| text.split(['\r', '\n']));
    lines
        .map(strip)
        .filter(|l| !l.is_empty())
        .map(|l| prefix(l, MAX_LINE).to_owned())
        .take(MAX_LINES)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_cleaned_and_capped() {
        let cases = [
            (
                json!({"lines": ["press cmd+t", " ", 3, "a\nb", "  wait 10  "]}),
                vec!["press cmd+t", "a", "b", "wait 10"],
            ),
            (json!({"lines": "done \"x\""}), vec!["done \"x\""]),
            (json!({"nope": 1}), vec![]),
            (json!(null), vec![]),
        ];
        for (arguments, expected) in cases {
            assert_eq!(lines(&arguments), expected);
        }
        assert_eq!(lines(&json!({"lines": vec!["wait 1"; 100]})).len(), MAX_LINES);
        assert_eq!(lines(&json!({"lines": ["x".repeat(5000)]}))[0].len(), MAX_LINE);
    }
}
