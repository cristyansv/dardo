//! A running Claude Code: the user's own CLI in print mode. Messages go in as
//! JSON lines and the reply's text comes out while the model writes it.
//!
//! It runs on the user's Claude plan and signs in by itself (`program`). It
//! runs locked down: no built-in tools, no MCP servers, no user or project
//! settings (so no hooks or plugins), no slash commands, no saved session and
//! an empty working folder. If it reports a tool or a server anyway, the turn
//! fails.

use std::fs::File;
use std::io::{self, Read, Seek};
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use async_stream::try_stream;
use freefall_kernel::config::Env;
use freefall_kernel::{Frame, ModelError, Role, StreamTiming};
use freefall_pycompat::text::{prefix, strip};
use futures_util::Stream;
use serde::Serialize;
use serde_json::Value;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::time::{Instant, timeout, timeout_at};

use crate::anthropic::{self, Content, Said};
use crate::program::{Program, Programs};

pub const INSTALL_HINT: &str = "Freefall could not find a trusted Claude Code CLI. Install it yourself (see \
                                claude.com/claude-code), run `claude` once to sign in, or set FREEFALL_CLAUDE_BIN to \
                                its absolute path.";
const SIGN_IN_HINT: &str = "Run `claude` once in Terminal and sign in with your Claude account.";
/// Words of a message about a missing sign-in.
const SIGN_IN_WORDS: [&str; 6] = ["login", "logged in", "log in", "sign in", "signed in", "auth"];

/// How long one turn may take before it is given up.
const TURN_LIMIT: Duration = Duration::from_secs(120);
const EXIT_LIMIT: Duration = Duration::from_secs(5);
const MAX_ERROR: usize = 300;

const LOCKED_DOWN: [&str; 14] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--include-partial-messages",
    "--tools",
    "",
    "--strict-mcp-config",
    "--setting-sources",
    "",
    "--disable-slash-commands",
    "--no-session-persistence",
];

/// The CLI as the user installed it.
#[derive(Debug, Clone)]
pub struct ClaudeCode {
    programs: Programs,
    /// `FREEFALL_CLAUDE_BIN`, an absolute path.
    chosen: Option<String>,
}

impl ClaudeCode {
    pub fn new(env: &Env) -> ClaudeCode {
        ClaudeCode { programs: Programs::new(env), chosen: env.get("FREEFALL_CLAUDE_BIN").map(str::to_owned) }
    }

    /// Looked up for every start: the user may install or update it meanwhile.
    pub fn find(&self) -> Result<Program, ModelError> {
        self.programs.find("claude", self.chosen.as_deref()).ok_or_else(|| ModelError::other(INSTALL_HINT))
    }

    /// It waits for its first message and nothing leaves this computer until
    /// then, so it can be started ahead of the turn that needs it: starting
    /// takes about as long as a short answer.
    pub fn start(&self, model: &str, system: &str) -> Result<ClaudeProcess, ModelError> {
        let program = self.find()?;
        spawn(&program, model, system).map_err(|e| ModelError::other(format!("could not start Claude Code: {e}")))
    }
}

fn spawn(program: &Program, model: &str, system: &str) -> io::Result<ClaudeProcess> {
    let folder = tempfile::Builder::new().prefix("freefall-claude-").tempdir()?;
    let errors = tempfile::tempfile()?;
    let mut child = program
        .command()
        .args(LOCKED_DOWN)
        .args(["--model", model, "--system-prompt", system])
        .current_dir(folder.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(errors.try_clone()?)
        .spawn()?;
    let (input, output) = child.stdin.take().zip(child.stdout.take()).expect("both are pipes");
    let output = BufReader::new(output);
    Ok(ClaudeProcess { child, input, output, errors, state: State::Ready, started: false, turns: 0, _folder: folder })
}

/// One process. It stops when it is dropped.
#[derive(Debug)]
pub struct ClaudeProcess {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    /// Its error output: a file, so that it never waits for a reader.
    errors: File,
    state: State,
    /// It reported how it started, with every tool off.
    started: bool,
    turns: u32,
    /// Empty, and gone with the process.
    _folder: TempDir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// It waits for a message.
    Ready,
    /// The answer is complete; the line that closes the turn is not read yet.
    Answered,
    /// In a turn, or left in one that failed or was cancelled. What is still
    /// to come on its output belongs to that turn, so it takes no other.
    InTurn,
}

impl ClaudeProcess {
    /// Whether it can take one more turn.
    pub fn usable(&mut self) -> bool {
        self.state != State::InTurn && matches!(self.child.try_wait(), Ok(None))
    }

    /// Finished turns. After the first one Claude Code knows the conversation
    /// so far, earlier screenshots included.
    pub fn turns(&self) -> u32 {
        self.turns
    }

    /// One turn: the text of the reply as it arrives. Dropping the stream
    /// before its end cancels the turn and stops the process.
    pub fn ask<'a>(
        &'a mut self,
        text: &'a str,
        images: &'a [Rc<Frame>],
        timing: &'a StreamTiming,
    ) -> impl Stream<Item = Result<String, ModelError>> + 'a {
        try_stream! {
            if !self.usable() {
                Err(ModelError::other("Claude Code session is not available"))?;
            }
            let deadline = Instant::now() + TURN_LIMIT;
            let late = |_| ModelError::other(format!("Claude Code gave no answer within {} s", TURN_LIMIT.as_secs()));
            let mut last_turn_open = self.state == State::Answered;
            let mut turn = Turn::begin(self);
            timeout_at(deadline, turn.0.send(text, images)).await.map_err(late)?;
            loop {
                let line = timeout_at(deadline, turn.0.read_line()).await.map_err(late)??;
                let event = read(&line, timing)?;
                if last_turn_open {
                    last_turn_open = event != Event::Closed;
                    continue;
                }
                match event {
                    Event::Started => {
                        timing.mark_headers();
                        turn.0.started = true;
                    }
                    Event::Other => {}
                    _ if !turn.0.started => {
                        Err(ModelError::other("Claude Code did not report how it started; refusing to plan"))?;
                    }
                    Event::Text(text) => {
                        timing.mark_token();
                        yield text;
                    }
                    Event::Answered => {
                        turn.end(State::Answered, timing);
                        break;
                    }
                    Event::Closed => {
                        turn.end(State::Ready, timing);
                        break;
                    }
                }
            }
        }
    }

    /// A process that is gone says why on its output, so a failed write is
    /// left for the next read.
    async fn send(&mut self, text: &str, images: &[Rc<Frame>]) {
        #[derive(Serialize)]
        struct Line<'a> {
            r#type: &'static str,
            message: Content<'a>,
        }
        let message = Content::new(Role::User, text, images);
        let mut line = serde_json::to_vec(&Line { r#type: "user", message }).expect("text and pictures are JSON");
        line.push(b'\n');
        let _ = self.input.write_all(&line).await;
    }

    async fn read_line(&mut self) -> Result<Value, ModelError> {
        let mut line = vec![];
        while self.output.read_until(b'\n', &mut line).await.is_ok_and(|n| n > 0) {
            if let Ok(event) = serde_json::from_slice(&line) {
                return Ok(event);
            }
            line.clear();
        }
        Err(self.ended().await)
    }

    /// Why its output ended.
    async fn ended(&mut self) -> ModelError {
        let _ = timeout(EXIT_LIMIT, self.child.wait()).await;
        let mut errors = vec![];
        let _ = self.errors.rewind().and_then(|()| self.errors.read_to_end(&mut errors));
        let errors = String::from_utf8_lossy(&errors);
        let why = strip(&errors);
        if signed_out(why) {
            not_signed_in()
        } else if why.is_empty() {
            ModelError::other("Claude Code ended without an answer")
        } else {
            ModelError::other(format!("Claude Code ended without an answer: {}", prefix(why, MAX_ERROR)))
        }
    }
}

/// A turn in progress. Cancelled or failed, it stops the process: it would go
/// on writing for nobody, on the user's plan.
struct Turn<'a>(&'a mut ClaudeProcess);

impl<'a> Turn<'a> {
    fn begin(process: &'a mut ClaudeProcess) -> Turn<'a> {
        process.state = State::InTurn;
        Turn(process)
    }

    fn end(&mut self, state: State, timing: &StreamTiming) {
        self.0.state = state;
        self.0.turns += 1;
        timing.mark_done();
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if self.0.state == State::InTurn {
            let _ = self.0.child.start_kill();
        }
    }
}

/// What a line of its output says.
#[derive(Debug, PartialEq)]
enum Event {
    Started,
    Text(String),
    /// The model's message is complete. Only bookkeeping follows.
    Answered,
    /// The turn is over.
    Closed,
    Other,
}

fn read(line: &Value, timing: &StreamTiming) -> Result<Event, ModelError> {
    match line["type"].as_str() {
        Some("system") if line["subtype"] == "init" => {
            if is_on(&line["tools"]) || is_on(&line["mcp_servers"]) {
                return Err(ModelError::other("Claude Code started with tools or MCP servers on; refusing to plan"));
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
        Some("result") if line["is_error"] == true => Err(result_error(line)),
        Some("result") => Ok(Event::Closed),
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
    let text = ["result", "subtype"].iter().find_map(|k| line[*k].as_str().filter(|t| !t.is_empty()));
    let text = text.unwrap_or("error");
    if signed_out(text) {
        return not_signed_in();
    }
    ModelError::other(format!("Claude Code error: {}", prefix(text, MAX_ERROR)))
}

fn signed_out(text: &str) -> bool {
    let text = text.to_lowercase();
    SIGN_IN_WORDS.iter().any(|w| text.contains(w))
}

fn not_signed_in() -> ModelError {
    ModelError::other(format!("Claude Code is not signed in. {SIGN_IN_HINT}"))
}

/// A process kept for several turns, for a conversation. When it is gone, was
/// cancelled or has taken its share of turns, a new one takes its place.
#[derive(Debug)]
pub struct KeptClaude {
    claude: ClaudeCode,
    model: String,
    system: String,
    /// Turns per process: each screenshot stays in Claude Code's context.
    share: u32,
    process: Option<ClaudeProcess>,
}

impl KeptClaude {
    pub fn new(claude: ClaudeCode, model: &str, system: &str, share: u32) -> KeptClaude {
        KeptClaude { claude, model: model.into(), system: system.into(), share, process: None }
    }

    /// The process for the next turn. Call it when a conversation starts and
    /// after a cancelled turn, so that the next turn does not wait for the
    /// start. A process without turns has not heard what was said before.
    pub fn process(&mut self) -> Result<&mut ClaudeProcess, ModelError> {
        let share = self.share;
        if !self.process.as_mut().is_some_and(|p| p.usable() && p.turns() < share) {
            self.process = None;
            self.process = Some(self.claude.start(&self.model, &self.system)?);
        }
        Ok(self.process.as_mut().expect("there is one now"))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::{Stub, env, frame};
    use futures_util::{StreamExt, TryStreamExt, pin_mut};
    use serde_json::json;
    use std::os::unix::process::ExitStatusExt;

    const ANSWER: &str = "start; say 'one '; say 'two\\n'; stop; result";

    fn started(stub: &Stub) -> ClaudeProcess {
        ClaudeCode::new(&stub.env()).start("claude-haiku-5-5", "SYS").unwrap()
    }

    async fn ask(process: &mut ClaudeProcess, text: &str) -> Result<String, ModelError> {
        process.ask(text, &[], &StreamTiming::start()).try_collect().await
    }

    /// The error of the first turn of a program that answers like this.
    async fn error(turn: &str) -> String {
        let stub = Stub::claude(turn);
        let mut process = started(&stub);
        let error = ask(&mut process, "x").await.unwrap_err().to_string();
        assert!(!process.usable());
        error
    }

    #[tokio::test]
    async fn sends_one_message_and_streams_the_reply() {
        let stub = Stub::claude(
            "start; event '{\"type\":\"stream_event\",\"event\":{\"type\":\"message_start\",\"message\":{\"usage\":\
             {\"input_tokens\":7}}}}'; say 'click 10 20\\n'; event 'not json'; say 'type \\\"hi\\\"\\n'; \
             event '{\"type\":\"stream_event\",\"event\":{\"type\":\"message_delta\",\"usage\":{\"output_tokens\":9}}}'; stop",
        );
        let (mut process, timing) = (started(&stub), StreamTiming::start());
        let pieces: Vec<String> = process.ask("now", &[frame(10, 10)], &timing).try_collect().await.unwrap();
        assert_eq!(pieces, ["click 10 20\n", "type \"hi\"\n"]);
        assert!(timing.headers() <= timing.first_token() && timing.first_token() <= timing.done());
        assert_eq!((timing.input_tokens.get(), timing.output_tokens.get()), (Some(7), Some(9)));
        let image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "/9hqcGVn"}});
        let content = json!([image, {"type": "text", "text": "now"}]);
        assert_eq!(stub.messages(), [json!({"type": "user", "message": {"role": "user", "content": content}})]);
    }

    #[tokio::test]
    async fn runs_locked_down_without_a_key_in_an_empty_folder() {
        let stub = Stub::claude(ANSWER);
        let mut process = started(&stub);
        ask(&mut process, "x").await.unwrap();
        assert_eq!(stub.seen("args")[..14], LOCKED_DOWN);
        assert_eq!(stub.seen("args")[14..], ["--model", "claude-haiku-5-5", "--system-prompt", "SYS"]);
        assert!(!stub.seen("env").iter().any(|v| v.contains("sk-ant") || v.starts_with("FREEFALL")));
        let folder = std::path::PathBuf::from(&stub.seen("folder")[0]);
        assert!(folder.file_name().unwrap().to_str().unwrap().starts_with("freefall-claude-"));
        assert_eq!(folder.read_dir().unwrap().count(), 0);
        drop(process);
        stub.wait_gone(0).await;
        assert!(!folder.exists());
    }

    #[tokio::test]
    async fn one_process_takes_several_turns() {
        // What follows an answer belongs to its turn and is not in the next.
        let stub = Stub::claude("start; say \"answer $n\"; stop; say late; result");
        let mut process = started(&stub);
        for n in 1..=3 {
            assert_eq!(ask(&mut process, "x").await.unwrap(), format!("answer {n}"));
            assert_eq!(process.turns(), n);
        }
        assert_eq!(stub.seen("pids").len(), 1);
    }

    #[tokio::test]
    async fn tools_that_are_on_stop_the_turn() {
        let on = |list: &str| format!("event '{{\"type\":\"system\",\"subtype\":\"init\",{list}}}'; say x; stop");
        for list in [r#""tools":["Bash"]"#, r#""tools":[],"mcp_servers":[{"name":"x"}]"#, r#""tools":{"Bash":1}"#] {
            assert!(error(&on(list)).await.contains("started with tools or MCP servers on"), "{list}");
        }
        let used = r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use"}}}"#;
        assert!(error(&format!("start; event '{used}'; stop")).await.contains("tried to use a tool"));
        assert!(error("say 'click 1 1'; stop; result").await.contains("did not report how it started"));
    }

    #[tokio::test]
    async fn says_why_there_is_no_answer() {
        let result = |text: &str| format!("start; event '{{\"type\":\"result\",\"is_error\":true,{text}}}'");
        let signed_out = "Claude Code is not signed in. Run `claude` once in Terminal and sign in with your Claude account.";
        let cases = [
            (result(r#""result":"Not logged in""#), signed_out),
            ("start; echo 'Please run /login' >&2; exit 1".into(), signed_out),
            (result(r#""result":"You have hit your limit""#), "Claude Code error: You have hit your limit"),
            (result(r#""subtype":"error_during_execution""#), "Claude Code error: error_during_execution"),
            ("start; exit 1".into(), "Claude Code ended without an answer"),
            ("echo ' no such model ' >&2; exit 1".into(), "Claude Code ended without an answer: no such model"),
        ];
        for (turn, expected) in cases {
            assert_eq!(error(&turn).await, expected, "{turn}");
        }
    }

    #[tokio::test]
    async fn a_cancelled_turn_stops_the_process() {
        let stub = Stub::claude("start; say 'click 1 1'; exec sleep 60");
        let mut process = started(&stub);
        {
            let timing = StreamTiming::start();
            let reply = process.ask("x", &[], &timing);
            pin_mut!(reply);
            assert_eq!(reply.next().await.unwrap().unwrap(), "click 1 1");
        }
        assert_eq!(process.child.wait().await.unwrap().signal(), Some(9));
        assert!(!process.usable());
        assert_eq!(ask(&mut process, "x").await.unwrap_err().to_string(), "Claude Code session is not available");
    }

    #[tokio::test(start_paused = true)]
    async fn a_turn_has_a_time_limit() {
        let stub = Stub::claude("exec sleep 60");
        let mut process = started(&stub);
        let error = ask(&mut process, "x").await.unwrap_err();
        assert_eq!(error.to_string(), "Claude Code gave no answer within 120 s");
    }

    #[test]
    fn a_missing_program_says_how_to_install_it() {
        for chosen in ["claude", "/nonexistent/claude"] {
            let error = ClaudeCode::new(&env(&[("FREEFALL_CLAUDE_BIN", chosen)])).start("m", "SYS").unwrap_err();
            assert_eq!(error.to_string(), INSTALL_HINT);
        }
    }

    #[tokio::test]
    async fn a_kept_process_is_replaced_after_its_share_or_when_it_is_gone() {
        let stub = Stub::claude("start; [ \"$n\" = 9 ] || say \"$n\"; stop; result");
        let mut kept = KeptClaude::new(ClaudeCode::new(&stub.env()), "m", "SYS", 2);
        // Started ahead, it is the one that takes the turn.
        assert_eq!(kept.process().unwrap().turns(), 0);
        for expected in ["1", "2", "1"] {
            assert_eq!(ask(kept.process().unwrap(), "x").await.unwrap(), expected);
        }
        stub.wait_gone(0).await;
        kept.process().unwrap().child.kill().await.unwrap();
        assert_eq!(ask(kept.process().unwrap(), "x").await.unwrap(), "1");
        assert_eq!(stub.seen("pids").len(), 3);
    }
}
