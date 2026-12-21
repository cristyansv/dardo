//! `claude-code:` plans on the user's Claude plan, through their own CLI.
//!
//! Every step is one turn of a process of its own: the planner sends the
//! whole prompt and context each time, so nothing is kept in Claude Code.

use std::cell::RefCell;

use async_stream::try_stream;
use freefall_kernel::config::Env;
use freefall_kernel::{Delta, Message, Model, ModelError, Role, Turn};
use futures_util::stream::LocalBoxStream;

use crate::claude_process::{ClaudeCode, ClaudeProcess, or_default};
use crate::prompt;

pub struct ClaudeCodeModel {
    name: String,
    model: String,
    claude: ClaudeCode,
    /// Started when the last step ended, for a next one with the same
    /// instructions: a step does not wait for the CLI to start.
    next: RefCell<Option<Ahead>>,
}

struct Ahead {
    system: String,
    process: ClaudeProcess,
}

impl ClaudeCodeModel {
    pub fn new(model: &str, env: &Env) -> ClaudeCodeModel {
        let model = or_default(model);
        ClaudeCodeModel {
            name: format!("claude-code:{model}"),
            model: model.into(),
            claude: ClaudeCode::new(env),
            next: RefCell::new(None),
        }
    }

    fn process(&self, system: &str) -> Result<ClaudeProcess, ModelError> {
        if let Some(mut ahead) = self.next.take()
            && ahead.system == system
            && ahead.process.usable()
        {
            return Ok(ahead.process);
        }
        self.claude.start(&self.model, None, system)
    }
}

impl Model for ClaudeCodeModel {
    fn name(&self) -> &str {
        &self.name
    }

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<Delta, ModelError>> {
        let system = prompt::system(turn.messages);
        let message = message(turn.messages);
        Box::pin(try_stream! {
            let mut process = self.process(&system)?;
            for await text in process.ask(&message, turn.images, turn.timing) {
                yield text?.into();
            }
            drop(process);
            // Without one the next step starts its own, and says why it cannot.
            let process = self.claude.start(&self.model, None, &system).ok();
            self.next.replace(process.map(|process| Ahead { system, process }));
        })
    }
}

/// Print mode takes user messages only, so what was said before goes in
/// front of the last one as a transcript.
fn message(messages: &[Message]) -> String {
    let said: Vec<&Message> = messages.iter().filter(|m| m.role != Role::System).collect();
    let (last, earlier) = match said.split_last() {
        Some((last, earlier)) if last.role == Role::User => (last.content.as_str(), earlier),
        _ => ("", said.as_slice()),
    };
    if !earlier.is_empty() {
        let earlier = prompt::transcript(earlier.iter().copied());
        return format!("Earlier in this conversation:\n\n{earlier}\n\n[user]\n{last}")
            .trim_end()
            .to_owned();
    }
    if last.is_empty() {
        "Continue.".into()
    } else {
        last.to_owned()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::{Stub, frame, text_of};
    use freefall_kernel::StreamTiming;
    use futures_util::{StreamExt, TryStreamExt};

    const ANSWER: &str = "start; say 'click 1 1'; stop; result";

    async fn step(model: &ClaudeCodeModel, system: &str) -> Result<String, ModelError> {
        let messages = [Message::new(Role::System, system), Message::new(Role::User, "go")];
        let timing = StreamTiming::start();
        model
            .stream(turn(&messages, &timing))
            .map_ok(|d| d.text)
            .try_collect()
            .await
    }

    fn turn<'a>(messages: &'a [Message], timing: &'a StreamTiming) -> Turn<'a> {
        Turn {
            messages,
            images: &[],
            tools: &[],
            max_tokens: 800,
            timing,
        }
    }

    #[tokio::test]
    async fn plans_one_step_with_the_screenshot() {
        let stub = Stub::claude(ANSWER);
        let model = ClaudeCodeModel::new("claude-haiku-5-5", &stub.env());
        assert_eq!(model.name(), "claude-code:claude-haiku-5-5");
        assert_eq!(text_of(&model, &[frame(10, 10)]).await, "click 1 1");
        assert!(stub.seen("args").ends_with(&["--system-prompt".into(), "SYS".into()]));
        assert_eq!(stub.messages()[0]["message"]["content"][0]["type"], "image");
        assert_eq!(stub.messages()[0]["message"]["content"][1]["text"], "go");
        assert_eq!(
            ClaudeCodeModel::new("", &stub.env()).name(),
            "claude-code:claude-sonnet-5-5"
        );
    }

    #[tokio::test]
    async fn the_next_step_finds_its_process_started() {
        let stub = Stub::claude("start; say \"$n $$\"; stop; result");
        let model = ClaudeCodeModel::new("m", &stub.env());
        let mut used = vec![];
        for (system, waiting) in [("A", 1), ("A", 2), ("B", 4)] {
            // One process per step, and with "A" it was started before it.
            let answer = step(&model, system).await.unwrap();
            let (turn, pid) = answer.split_once(' ').unwrap();
            assert_eq!(turn, "1", "a step never sees the one before it");
            used.push(pid.to_owned());
            stub.wait_seen("pids", waiting + 1).await;
        }
        let started = stub.seen("pids");
        assert_eq!(used, [&*started[0], &*started[1], &*started[3]], "of {started:?}");
        // Dropping the model stops the one that waits.
        drop(model);
        for i in 0..started.len() {
            stub.wait_gone(i).await;
        }
    }

    #[tokio::test]
    async fn a_dropped_step_stops_its_process() {
        let stub = Stub::claude("start; say 'click 1 1'; exec sleep 60");
        let model = ClaudeCodeModel::new("m", &stub.env());
        let (messages, timing) = ([Message::new(Role::User, "go")], StreamTiming::start());
        let first = model.stream(turn(&messages, &timing)).next().await;
        assert_eq!(first.unwrap().unwrap().text, "click 1 1");
        stub.wait_gone(0).await;
        assert_eq!(stub.messages().len(), 1);
        assert!(model.next.borrow().is_none());
    }

    #[tokio::test]
    async fn a_failed_step_is_not_followed_by_a_start() {
        let stub = Stub::claude("start; exit 1");
        let model = ClaudeCodeModel::new("m", &stub.env());
        assert!(
            step(&model, "A")
                .await
                .unwrap_err()
                .to_string()
                .contains("without an answer")
        );
        assert!(model.next.borrow().is_none());
    }

    #[test]
    fn earlier_messages_become_a_transcript() {
        let said =
            |roles: &[(Role, &str)]| message(&roles.iter().map(|(r, t)| Message::new(*r, *t)).collect::<Vec<_>>());
        use Role::*;
        assert_eq!(said(&[(System, "SYS"), (User, "now")]), "now");
        assert_eq!(said(&[(System, "SYS")]), "Continue.");
        assert_eq!(
            said(&[(User, "first"), (Assistant, "ok"), (System, "SYS"), (User, "now")]),
            "Earlier in this conversation:\n\n[user]\nfirst\n\n[assistant]\nok\n\n[user]\nnow"
        );
        assert_eq!(
            said(&[(User, "first"), (Assistant, "ok")]),
            "Earlier in this conversation:\n\n[user]\nfirst\n\n[assistant]\nok\n\n[user]"
        );
    }
}
