//! What the tests of the adapters share.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use freefall_http::testing::{Answer, StubServer};
use freefall_kernel::config::Env;
use freefall_kernel::{Delta, Frame, Message, Model, ModelError, Role, StreamTiming, Turn};
use futures_util::TryStreamExt;
use serde_json::Value;

pub fn env(vars: &[(&str, &str)]) -> Env {
    vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// A screenshot whose bytes are not a picture: no adapter looks inside.
pub fn frame(width: u32, height: u32) -> Rc<Frame> {
    Rc::new(Frame::new(b"\xff\xd8jpeg".to_vec(), width, height, 0.0))
}

/// The pieces of the reply to one user message.
pub async fn reply_to(
    model: &dyn Model,
    text: &str,
    images: &[Rc<Frame>],
    timing: &StreamTiming,
) -> Result<Vec<Delta>, ModelError> {
    let messages = [Message::new(Role::System, "SYS"), Message::new(Role::User, text)];
    model
        .stream(Turn {
            messages: &messages,
            images,
            max_tokens: 800,
            timing,
        })
        .try_collect()
        .await
}

pub async fn text_of(model: &dyn Model, images: &[Rc<Frame>]) -> String {
    let pieces = reply_to(model, "go", images, &StreamTiming::start())
        .await
        .expect("a reply");
    pieces.into_iter().map(|d| d.text).collect()
}

/// The tokens it read, those of them that it had kept, and those it wrote.
pub fn counted(timing: &StreamTiming) -> (Option<u64>, Option<u64>, Option<u64>) {
    let StreamTiming {
        input_tokens,
        cached_tokens,
        output_tokens,
        ..
    } = timing;
    (input_tokens.get(), cached_tokens.get(), output_tokens.get())
}

/// A reply of a service: its events, and the end.
pub fn events(events: &[Value]) -> Answer {
    let lines: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
    Answer::ok(lines + "data: [DONE]\n\n")
}

/// The bodies a server was sent.
pub fn sent(server: &StubServer) -> Vec<Value> {
    server.requests().iter().map(|r| r.json()).collect()
}

/// An executable shell script called `name` in `folder`.
#[cfg(unix)]
pub fn script(folder: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(folder).unwrap();
    let path = folder.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Waits for something a program does. That takes real time, whatever the
/// clock of the test says.
#[cfg(unix)]
pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..5000 {
        if done() {
            return;
        }
        let pause = || std::thread::sleep(std::time::Duration::from_millis(2));
        tokio::task::spawn_blocking(pause).await.unwrap();
    }
    panic!("this never happened: {what}");
}

/// For a test whose clock is paused: no time passes as long as this lives,
/// however busy the machine is. Afterwards a time limit passes as soon as
/// nothing else happens.
#[cfg(unix)]
#[must_use]
pub fn stand_still() -> std::sync::mpsc::Sender<()> {
    let (held, released) = std::sync::mpsc::channel();
    // Tokio does not move a paused clock while a blocking task runs.
    tokio::task::spawn_blocking(move || released.recv());
    held
}

/// Stands in for a program the user installed: a shell script that writes
/// down what it is given.
#[cfg(unix)]
pub struct Stub(tempfile::TempDir);

#[cfg(unix)]
impl Stub {
    fn new(name: &str, body: &str) -> Stub {
        let dir = tempfile::tempdir().unwrap();
        let start = format!(
            "seen='{}'\nenv > \"$seen/env\"\npwd > \"$seen/folder\"\n",
            dir.path().display()
        );
        script(&dir.path().join("bin"), name, &(start + body));
        Stub(dir)
    }

    /// `turn` is run for every message, in shell. It can use `$n` (the
    /// message's number) and these: `start`, `say TEXT` (as JSON writes it),
    /// `event JSON`, `stop`, `result`, `fail FIELDS` (a result that is an
    /// error), and `interrupted`, which goes on until it is interrupted and
    /// ends as the CLI does then. An interrupt between two turns gets `heard`.
    /// `wait_for NAME` waits until the test tells it NAME.
    pub fn claude(turn: &str) -> Stub {
        Stub::new("claude", &include_str!("testing/claude.sh").replace("TURN", turn))
    }

    /// `turn` is run for every turn, in shell. It can use `$thread` and
    /// these: `lines ID CALL LINES` (a call of the tool, and its answer),
    /// `ask ID METHOD PARAMS`, `note METHOD PARAMS`, `chat TEXT`, `finish`
    /// and `wait_for NAME`.
    pub fn codex(turn: &str) -> Stub {
        Stub::new("codex", &include_str!("testing/codex.sh").replace("TURN", turn))
    }

    /// Other values for the variables at the top of `codex.sh`, from the
    /// next start on.
    pub fn set(&self, variables: &str) {
        std::fs::write(self.0.path().join("settings"), variables).unwrap();
    }

    /// The brain's environment, with this program chosen and a key in it.
    pub fn env(&self) -> Env {
        let bin = |name| self.0.path().join("bin").join(name).to_str().unwrap().to_owned();
        env(&[
            ("HOME", self.0.path().to_str().unwrap()),
            ("PATH", ""),
            ("FREEFALL_CLAUDE_BIN", &bin("claude")),
            ("FREEFALL_CODEX_BIN", &bin("codex")),
            ("ANTHROPIC_API_KEY", "sk-ant-test-not-real"),
        ])
    }

    /// Lets a program go on that said `wait_for NAME`.
    pub fn tell(&self, name: &str) {
        std::fs::write(self.0.path().join(name), "").unwrap();
    }

    /// The lines of what it wrote down.
    pub fn seen(&self, what: &str) -> Vec<String> {
        let text = std::fs::read_to_string(self.0.path().join(what)).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// The messages it was sent.
    pub fn messages(&self) -> Vec<Value> {
        self.seen("messages")
            .iter()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// Waits until it wrote down `n` lines of `what`.
    pub async fn wait_seen(&self, what: &str, n: usize) -> Vec<String> {
        until(&format!("{n} lines of {what}"), || self.seen(what).len() >= n).await;
        self.seen(what)
    }

    /// Waits until the process of start `i` is gone. The runtime has to run
    /// meanwhile: it collects the processes that were dropped.
    pub async fn wait_gone(&self, i: usize) {
        let pid = self.seen("pids")[i]
            .parse()
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .unwrap();
        until(&format!("process {i} is gone"), || {
            rustix::process::test_kill_process(pid).is_err()
        })
        .await;
    }
}
