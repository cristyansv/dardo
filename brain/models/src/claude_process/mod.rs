//! A running Claude Code: the user's own CLI in print mode. Messages go in as
//! JSON lines and the reply's text comes out while the model writes it.
//!
//! It runs on the user's Claude plan and signs in by itself (`program`). It
//! runs locked down: no built-in tools, no MCP servers, no user or project
//! settings (so no hooks or plugins), no slash commands, no saved session and
//! an empty working folder. If it reports a tool or a server anyway, the turn
//! fails.

mod events;
mod kept;
mod launch;
mod setup;

use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Seek};
use std::rc::Rc;
use std::time::Duration;

use async_stream::try_stream;
use freefall_kernel::{Frame, ModelError, Role, StreamTiming};
use freefall_text::text::strip;
use futures_util::Stream;
use serde::Serialize;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::time::{Instant, timeout, timeout_at};

use crate::anthropic::Content;
pub(crate) use events::SIGN_IN_HINT;
use events::{Event, exit_error, read};
pub use kept::KeptClaude;
pub use launch::ClaudeCode;
pub(crate) use launch::or_default;

/// How long one turn may take before it is given up.
const TURN_LIMIT: Duration = Duration::from_secs(120);
/// How long an interrupted turn may take to end. It takes a few milliseconds;
/// a new process takes over a second to answer.
const INTERRUPT_LIMIT: Duration = Duration::from_secs(2);
/// How long that may take when it still starts. A busy computer needs many
/// seconds for it, and a new process would have to start too.
const START_LIMIT: Duration = Duration::from_secs(60);
/// How long a reply may take to begin once its turn has. One in a thousand takes
/// longer, and it is that request alone: another one is answered at once.
const BEGINS_WITHIN: Duration = Duration::from_secs(2);
/// What it is told then, before the same message.
const AGAIN: &str = "[That did not reach you, and nobody interrupted anything. Here it is once more.]";
const EXIT_LIMIT: Duration = Duration::from_secs(5);

/// One process. It stops when it is dropped.
#[derive(Debug)]
pub(crate) struct ClaudeProcess {
    child: Child,
    input: ChildStdin,
    /// What it was not told yet. Together with `line` it lets a turn go on
    /// from where its reader left it.
    unsent: VecDeque<u8>,
    output: BufReader<ChildStdout>,
    /// The part of a line that was read.
    line: Vec<u8>,
    /// Its error output: a file, so that it never waits for a reader.
    errors: File,
    state: State,
    turns: u32,
    /// How long the last reply took to begin.
    began_after: Duration,
    /// Empty, and gone with the process.
    _folder: TempDir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// It waits for a message. The line that closes the last turn may still
    /// come.
    Idle,
    /// It has a message, and its turn has not begun.
    Asked,
    Answering,
    /// It was told to stop answering.
    Interrupted,
    /// It takes no other turn.
    Failed,
}

enum Piece {
    Text(String),
    /// The reply is complete.
    End,
    /// It should have begun by now.
    Late,
}

impl ClaudeProcess {
    /// Whether it can take one more turn.
    pub fn usable(&mut self) -> bool {
        self.state == State::Idle && matches!(self.child.try_wait(), Ok(None))
    }

    /// The same, after a turn whose reply was dropped is brought to its end.
    async fn ready(&mut self) -> bool {
        let limit = match self.state {
            State::Asked if self.turns == 0 => START_LIMIT,
            State::Asked | State::Answering | State::Interrupted => INTERRUPT_LIMIT,
            State::Idle | State::Failed => return self.usable(),
        };
        let _ = timeout(limit, self.interrupt()).await;
        self.usable()
    }

    /// One turn: the text of the reply as it arrives. When the stream is
    /// dropped before its end the process is left in the turn.
    pub fn ask<'a>(
        &'a mut self,
        text: &'a str,
        images: &'a [Rc<Frame>],
        timing: &'a StreamTiming,
    ) -> impl Stream<Item = Result<String, ModelError>> + 'a {
        try_stream! {
            if !self.usable() {
                Err(not_available())?;
            }
            self.tell(message(text, images));
            let deadline = Instant::now() + TURN_LIMIT;
            let mut may_be_late = true;
            loop {
                match self.piece(deadline, may_be_late, timing).await? {
                    Piece::Text(text) => {
                        timing.mark_token();
                        may_be_late = false;
                        yield text;
                    }
                    Piece::End => break,
                    Piece::Late => {
                        may_be_late = false;
                        // One that does not even stop may still answer.
                        if let Ok(Ok(())) = timeout(INTERRUPT_LIMIT, self.interrupt()).await {
                            self.tell(message(&format!("{AGAIN}\n\n{text}"), images));
                        }
                    }
                }
            }
            self.end_turn();
            timing.mark_done();
        }
    }

    fn tell(&mut self, message: VecDeque<u8>) {
        (self.state, self.unsent) = (State::Asked, message);
    }

    /// The next piece of the reply. A turn that fails stops the process: it
    /// would go on for nobody, on the user's plan.
    async fn piece(
        &mut self,
        deadline: Instant,
        may_be_late: bool,
        timing: &StreamTiming,
    ) -> Result<Piece, ModelError> {
        // Where the way to the model is slow, the next reply is late, too.
        let patience = BEGINS_WITHIN.max(4 * self.began_after);
        let mut started = None;
        let piece = timeout_at(deadline, async {
            loop {
                let event = match started {
                    None => self.event(timing).await,
                    Some(at) => match timeout_at(at + patience, self.event(timing)).await {
                        Ok(event) => event,
                        Err(_) => return Ok(Piece::Late),
                    },
                };
                match event? {
                    Event::Text(text) => return Ok(Piece::Text(text)),
                    Event::Answered => return Ok(Piece::End),
                    Event::Over(how) => return how.map(|()| Piece::End),
                    Event::Started => {
                        timing.mark_headers();
                        started = may_be_late.then(Instant::now);
                    }
                    // It asks again by itself where the connection was lost, and
                    // the two in one would be other commands.
                    Event::Begins if timing.first_token().is_some() => {
                        let why = "Claude Code lost the connection in the middle of its reply";
                        return Err(ModelError::network(why));
                    }
                    Event::Begins => {
                        if let Some(at) = started.take() {
                            self.began_after = at.elapsed();
                        }
                    }
                    Event::Other => {}
                }
            }
        });
        let piece = piece.await.unwrap_or_else(|_| {
            let limit = TURN_LIMIT.as_secs();
            Err(ModelError::other(format!(
                "Claude Code gave no answer within {limit} s"
            )))
        });
        if piece.is_err() {
            self.state = State::Failed;
            let _ = self.child.start_kill();
        }
        piece
    }

    /// Ends the turn it is in. What was asked stays in its conversation.
    async fn interrupt(&mut self) -> Result<(), ModelError> {
        let nobody = StreamTiming::start();
        loop {
            // Before the turn has begun there is nothing to interrupt.
            if self.state == State::Answering {
                let request = json!({
                    "type": "control_request",
                    "request_id": format!("turn-{}", self.turns),
                    "request": {"subtype": "interrupt"},
                });
                self.unsent.extend(format!("{request}\n").into_bytes());
                self.state = State::Interrupted;
            }
            // It may have been over before the interrupt came: all the same.
            if let Event::Over(_) = self.event(&nobody).await? {
                self.end_turn();
                return Ok(());
            }
        }
    }

    fn end_turn(&mut self) {
        self.state = State::Idle;
        self.turns += 1;
    }

    /// The next event of its turn, once it was told everything.
    async fn event(&mut self, timing: &StreamTiming) -> Result<Event, ModelError> {
        // A process that is gone says why on its output, so a failed write is
        // left for the read.
        let _ = self.input.write_all_buf(&mut self.unsent).await;
        loop {
            let event = read(&self.read_line().await?, timing)?;
            if self.state == State::Asked {
                match &event {
                    Event::Other => {}
                    Event::Started => self.state = State::Answering,
                    // It closes the turn before, which was left at the end of
                    // its answer.
                    Event::Over(_) if self.turns > 0 => continue,
                    Event::Over(Err(error)) => return Err(error.clone()),
                    _ if self.turns == 0 => {
                        let why = "Claude Code did not report how it started; refusing to plan";
                        return Err(ModelError::other(why));
                    }
                    // It said in an earlier turn how it started.
                    _ => self.state = State::Answering,
                }
            }
            return Ok(event);
        }
    }

    async fn read_line(&mut self) -> Result<Value, ModelError> {
        while self.output.read_until(b'\n', &mut self.line).await.is_ok_and(|n| n > 0) {
            let event = serde_json::from_slice(&self.line);
            self.line.clear();
            if let Ok(event) = event {
                return Ok(event);
            }
        }
        Err(self.ended().await)
    }

    /// Why its output ended.
    async fn ended(&mut self) -> ModelError {
        let _ = timeout(EXIT_LIMIT, self.child.wait()).await;
        let mut errors = vec![];
        let _ = self.errors.rewind().and_then(|()| self.errors.read_to_end(&mut errors));
        exit_error(strip(&String::from_utf8_lossy(&errors)))
    }
}

/// The line that asks for a reply.
fn message(text: &str, images: &[Rc<Frame>]) -> VecDeque<u8> {
    #[derive(Serialize)]
    struct Line<'a> {
        r#type: &'static str,
        message: Content<'a>,
    }
    let message = Content::new(Role::User, text, images);
    let mut line = serde_json::to_vec(&Line {
        r#type: "user",
        message,
    })
    .expect("text and pictures are JSON");
    line.push(b'\n');
    line.into()
}

fn not_available() -> ModelError {
    ModelError::other("Claude Code session is not available")
}

#[cfg(all(test, unix))]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::testing::{Stub, counted, frame, stand_still, until};
    use futures_util::future::join;
    use futures_util::{StreamExt, TryStreamExt};
    use tokio::time::sleep;

    fn started(stub: &Stub) -> ClaudeProcess {
        ClaudeCode::new(&stub.env()).start("m", None, "SYS").unwrap()
    }

    async fn ask(process: &mut ClaudeProcess, text: &str) -> Result<String, ModelError> {
        process.ask(text, &[], &StreamTiming::start()).try_collect().await
    }

    /// The error of the first turn of a program that answers like this. It
    /// gets no other turn, whatever else it writes.
    async fn error(turn: &str) -> String {
        let stub = Stub::claude(turn);
        let mut process = started(&stub);
        let error = ask(&mut process, "x").await.unwrap_err();
        assert!(!process.ready().await);
        until("it stops", || process.child.try_wait().unwrap().is_some()).await;
        error.to_string()
    }

    #[tokio::test]
    async fn sends_one_message_and_streams_the_reply() {
        let stub = Stub::claude(
            "start; event '{\"type\":\"stream_event\",\"event\":{\"type\":\"message_start\",\"message\":{\"usage\":\
             {\"input_tokens\":7}}}}'; say 'click 10 20\\n'; event 'not json'; say 'type \\\"hi\\\"\\n'; \
             event '{\"type\":\"stream_event\",\"event\":{\"type\":\"message_delta\",\"usage\":{\"output_tokens\":9}}}'; stop",
        );
        let (mut process, timing) = (started(&stub), StreamTiming::start());
        let pieces: Vec<String> = process
            .ask("now", &[frame(10, 10)], &timing)
            .try_collect()
            .await
            .unwrap();
        assert_eq!(pieces, ["click 10 20\n", "type \"hi\"\n"]);
        assert!(timing.headers() <= timing.first_token() && timing.first_token() <= timing.done());
        assert_eq!(counted(&timing), (Some(7), None, Some(9)));
        let image =
            json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "/9hqcGVn"}});
        let content = json!([image, {"type": "text", "text": "now"}]);
        assert_eq!(
            stub.messages(),
            [json!({"type": "user", "message": {"role": "user", "content": content}})]
        );
    }

    #[tokio::test]
    async fn a_reply_that_begins_once_more_is_broken_off() {
        let begins = "event '{\"type\":\"stream_event\",\"event\":{\"type\":\"message_start\"}}'";
        let again = "say 'press tab\\n'; say 'press sp'";
        // Nothing was written yet the first time.
        let stub = Stub::claude(&format!(
            "start; {begins}; {begins}; {again}; {begins}; {again}; stop; result"
        ));
        let (mut process, timing) = (started(&stub), StreamTiming::start());
        let pieces: Vec<_> = process.ask("x", &[], &timing).collect().await;
        let lost = ModelError::network("Claude Code lost the connection in the middle of its reply");
        assert_eq!(pieces, [Ok("press tab\n".into()), Ok("press sp".into()), Err(lost)]);
    }

    #[tokio::test]
    async fn one_process_takes_several_turns() {
        // What follows an answer belongs to its turn and is not in the next.
        let late = "stop; event '{\"type\":\"rate_limit_event\"}'; fail '\"result\":\"late\"'";
        for started_line in ["start", "[ \"$n\" -gt 1 ] || start"] {
            let stub = Stub::claude(&format!("{started_line}; say \"answer $n\"; {late}"));
            let mut process = started(&stub);
            for n in 1..=3 {
                assert_eq!(ask(&mut process, "x").await.unwrap(), format!("answer {n}"));
                assert_eq!(process.turns, n);
            }
            assert_eq!(stub.seen("pids").len(), 1);
        }
    }

    #[tokio::test]
    async fn tools_that_are_on_stop_the_turn() {
        let on =
            |list: &str| format!("event '{{\"type\":\"system\",\"subtype\":\"init\",{list}}}'; say x; stop; result");
        for list in [
            r#""tools":["Bash"]"#,
            r#""tools":[],"mcp_servers":[{"name":"x"}]"#,
            r#""tools":{"Bash":1}"#,
        ] {
            assert!(
                error(&on(list)).await.contains("started with tools or MCP servers on"),
                "{list}"
            );
        }
        let used =
            r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use"}}}"#;
        assert!(
            error(&format!("start; event '{used}'; stop; result"))
                .await
                .contains("tried to use a tool")
        );
        for unchecked in ["say 'click 1 1'; stop; result", "stop; result", "result"] {
            assert!(
                error(unchecked).await.contains("did not report how it started"),
                "{unchecked}"
            );
        }
    }

    #[tokio::test]
    async fn says_why_there_is_no_answer() {
        let signed_out =
            "Claude Code is not signed in. Run `claude` once in Terminal and sign in with your Claude account.";
        let (long, cut) = ("x".repeat(400), "x".repeat(300));
        for (turn, expected) in [
            (r#"start; fail '"result":"Not logged in"'"#, signed_out),
            (r#"fail '"result":"Invalid API key. Please run /login"'"#, signed_out),
            ("start; echo 'Please run /login' >&2; exit 1", signed_out),
            (
                r#"start; fail '"subtype":"success","result":"You have hit your limit"'"#,
                "Claude Code error: You have hit your limit",
            ),
            (
                r#"start; fail '"subtype":"error_during_execution"'"#,
                "Claude Code error: error_during_execution",
            ),
            ("start; exit 1", "Claude Code ended without an answer"),
            (
                "echo ' no such model ' >&2; exit 1",
                "Claude Code ended without an answer: no such model",
            ),
            (
                &format!("start; fail '\"result\":\"{long}\"'"),
                &format!("Claude Code error: {cut}"),
            ),
            (
                &format!("echo {long} >&2; exit 1"),
                &format!("Claude Code ended without an answer: {cut}"),
            ),
        ] {
            assert_eq!(error(turn).await, expected, "{turn}");
        }
    }

    /// The head of a reply.
    const BEGINS: &str = "event '{\"type\":\"stream_event\",\"event\":{\"type\":\"message_start\",\"message\":\
                          {\"usage\":{\"input_tokens\":7}}}}'";

    /// One turn. No time passes before it is `there`, then this much, and after
    /// that none until it `ends`.
    async fn ask_and_wait(
        stub: &Stub,
        process: &mut ClaudeProcess,
        there: impl Fn(&StreamTiming) -> bool,
        passes: Duration,
        ends: impl Fn() -> bool,
    ) -> Result<String, ModelError> {
        let (timing, is_over, clock) = (StreamTiming::start(), Cell::new(false), stand_still());
        let waits = async {
            until("it is there", || there(&timing)).await;
            drop(clock);
            sleep(passes).await;
            let _clock = stand_still();
            stub.tell("go");
            until("it ends", || is_over.get() || ends()).await;
        };
        let answers = async {
            let answer = process.ask("now", &[frame(10, 10)], &timing).try_collect().await;
            is_over.set(true);
            answer
        };
        join(answers, waits).await.0
    }

    fn has_started(timing: &StreamTiming) -> bool {
        timing.headers().is_some()
    }

    fn sent(stub: &Stub) -> Vec<Value> {
        stub.messages().iter().map(|line| line["type"].clone()).collect()
    }

    /// One request hangs, and another one is answered at once.
    #[tokio::test(start_paused = true)]
    async fn a_reply_that_does_not_begin_is_asked_for_once_more() {
        let stub = Stub::claude(&format!(
            "start; if [ \"$n\" = 1 ]; then interrupted; else {BEGINS}; say \"$n\"; stop; result; fi"
        ));
        let mut process = started(&stub);
        let asked = Instant::now();
        let answer = ask_and_wait(&stub, &mut process, has_started, BEGINS_WITHIN, || false).await;
        assert_eq!((answer.unwrap().as_str(), asked.elapsed()), ("2", BEGINS_WITHIN));
        assert_eq!(sent(&stub), ["user", "control_request", "user"]);
        let messages = stub.messages();
        let part = |message: usize, part: usize| messages[message]["message"]["content"][part].clone();
        assert_eq!(part(2, 0), part(0, 0), "with the picture");
        assert_eq!(part(2, 1)["text"], format!("{AGAIN}\n\nnow"));
        let _clock = stand_still();
        assert_eq!(ask(&mut process, "x").await.unwrap(), "3", "it goes on as ever");
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_is_asked_again_who_still_starts_or_who_thinks() {
        let is_there = |_: &StreamTiming| true;
        let has_begun = |timing: &StreamTiming| timing.input_tokens.get().is_some();
        let late = format!("wait_for go; start; {BEGINS}; say 1; stop; result");
        let thinks = format!("start; {BEGINS}; wait_for go; say 1; stop; result");
        for (turn, begins, passes) in [
            (late, &is_there as &dyn Fn(&StreamTiming) -> bool, 3),
            (thinks, &has_begun, 60),
        ] {
            let stub = Stub::claude(&turn);
            let mut process = started(&stub);
            let passes = Duration::from_secs(passes);
            let answer = ask_and_wait(&stub, &mut process, begins, passes, || false).await;
            assert_eq!(answer.unwrap(), "1", "{turn}");
            assert_eq!(sent(&stub), ["user"], "{turn}");
        }
    }

    /// Where every request takes long, each one twice would take longer.
    #[tokio::test(start_paused = true)]
    async fn who_took_long_the_last_time_may_take_longer() {
        let stub = Stub::claude(&format!(
            "start; wait_for go; rm \"$seen/go\"; {BEGINS}; say \"$n\"; stop; result"
        ));
        let mut process = started(&stub);
        for (n, passes) in [("1", 1), ("2", 3)] {
            let passes = Duration::from_secs(passes);
            let answer = ask_and_wait(&stub, &mut process, has_started, passes, || false).await;
            assert_eq!(answer.unwrap(), n);
        }
        assert_eq!(sent(&stub), ["user", "user"]);
    }

    #[tokio::test(start_paused = true)]
    async fn it_is_asked_again_only_once() {
        let stub = Stub::claude("start; interrupted");
        let mut process = started(&stub);
        let is_asked_again = || stub.messages().len() == 3;
        let answer = ask_and_wait(&stub, &mut process, has_started, BEGINS_WITHIN, is_asked_again).await;
        assert_eq!(
            answer.unwrap_err().to_string(),
            "Claude Code gave no answer within 120 s"
        );
        assert_eq!(sent(&stub), ["user", "control_request", "user"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_turn_has_a_time_limit() {
        assert_eq!(
            error("exec cat > /dev/null").await,
            "Claude Code gave no answer within 120 s"
        );
    }
}
