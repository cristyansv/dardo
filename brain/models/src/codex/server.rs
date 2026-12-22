//! A running `codex app-server`, one for all turns: JSON messages, one per
//! line, both ways. An answer goes to who asked, and what Codex says about a
//! thread to who reads that thread.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::{Job, ModelError};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout};
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::{Mutex, oneshot};
use tokio::time::timeout;

use super::SIGN_IN_HINT;
use super::launch::Launch;
use super::problem::{Asked, problem};
use crate::program::Program;

const START_LIMIT: Duration = Duration::from_secs(30);
const REQUEST_LIMIT: Duration = Duration::from_secs(60);
/// Once its input ends it stops by itself. It may be writing its own sign-in
/// file, so it gets a moment for that.
const STOP_LIMIT: Duration = Duration::from_secs(2);
const MAX_PAGES: usize = 50;
const MAX_ERROR: usize = 400;

thread_local! {
    /// The one that runs. It outlives the models that use it, so the next
    /// task does not wait for a start.
    static RUNNING: Rc<Mutex<Option<Rc<Server>>>> = Rc::default();
}

pub struct Server {
    program: PathBuf,
    launch: Launch,
    child: Option<Child>,
    input: UnboundedSender<Vec<u8>>,
    inbox: Rc<Inbox>,
    next_id: Cell<u64>,
    _jobs: [Job<()>; 2],
}

/// Who waits for what.
#[derive(Default)]
struct Inbox {
    answers: RefCell<HashMap<u64, oneshot::Sender<Value>>>,
    threads: RefCell<HashMap<String, UnboundedSender<Value>>>,
    /// The end of its error output, once it stopped.
    stopped: OnceCell<String>,
}

#[derive(Serialize)]
struct Request<'a, P> {
    id: u64,
    method: &'a str,
    params: &'a P,
}

impl Server {
    /// The running one when it has this command line. A caller that comes
    /// during a start waits for that one.
    pub async fn shared(codex: &Program, launch: &Launch, folder: &Path) -> Result<Rc<Server>, ModelError> {
        let running = RUNNING.with(Rc::clone);
        let mut running = running.lock().await;
        if let Some(server) = running.as_ref().filter(|s| s.is_running(codex, launch)) {
            return Ok(server.clone());
        }
        *running = None;
        let server = Rc::new(Server::start(codex, launch, folder)?);
        server.prepare().await?;
        *running = Some(server.clone());
        Ok(server)
    }

    fn is_running(&self, codex: &Program, launch: &Launch) -> bool {
        self.inbox.stopped.get().is_none() && self.program == codex.path() && self.launch == *launch
    }

    fn start(codex: &Program, launch: &Launch, folder: &Path) -> Result<Server, ModelError> {
        let mut command = codex.command();
        command.args(&launch.args).current_dir(folder);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|e| ModelError::other(format!("could not start the Codex CLI ({e})")))?;
        let stdin = child.stdin.take().expect("a pipe");
        let stdout = child.stdout.take().expect("a pipe");
        let stderr = child.stderr.take().expect("a pipe");
        let (input, lines) = unbounded_channel();
        let inbox = Rc::new(Inbox::default());
        let reader = read(stdout, stderr, inbox.clone(), input.clone());
        Ok(Server {
            program: codex.path().to_owned(),
            launch: launch.clone(),
            child: Some(child),
            input,
            inbox,
            next_id: Cell::new(0),
            _jobs: [Job::spawn(write(stdin, lines)), Job::spawn(reader)],
        })
    }

    /// Before any thread: signed in, and without a tool of somebody else.
    async fn prepare(&self) -> Result<(), ModelError> {
        // It wants a version too, and only passes it on.
        let client = json!({"name": "freefall", "title": "Freefall", "version": "1"});
        // The tool Freefall offers is still an experiment of this protocol.
        let hello = json!({"clientInfo": client, "capabilities": {"experimentalApi": true}});
        self.request_within("initialize", &hello, START_LIMIT).await?;
        self.send(&json!({"method": "initialized"}));
        let account = self.request_within("account/read", &json!({}), START_LIMIT).await?;
        self.check_servers_are_off().await?;
        // It reads the sign-in once, at its start. A signed-out one is not
        // kept, so that the next request sees a `codex login`.
        if account["account"].is_null() {
            return Err(ModelError::other(format!(
                "the Codex CLI is not signed in. {SIGN_IN_HINT}"
            )));
        }
        Ok(())
    }

    /// Asks the running Codex itself. It may only name servers that were
    /// turned off, without tools.
    async fn check_servers_are_off(&self) -> Result<(), ModelError> {
        let unsure = |why: &str| {
            ModelError::other(format!(
                "could not confirm that Codex MCP servers are off ({why}), so Freefall will not use this Codex"
            ))
        };
        let mut ask = json!({"detail": "toolsAndAuthOnly"});
        for _ in 0..MAX_PAGES {
            let page = self.request_within("mcpServerStatus/list", &ask, START_LIMIT).await;
            let page = page.map_err(|e| unsure(&e.to_string()))?;
            for server in page["data"].as_array().ok_or_else(|| unsure("unexpected answer"))? {
                let name = server["name"].as_str().unwrap_or_default();
                let tools = server["tools"]
                    .as_object()
                    .map_or(!server["tools"].is_null(), |t| !t.is_empty());
                if tools || !self.launch.servers_off.iter().any(|off| off == name) {
                    return Err(ModelError::other(format!(
                        "the Codex MCP server {name:?} is still on, so Freefall will not use this Codex. Disable it in \
                         ~/.codex/config.toml"
                    )));
                }
            }
            match page["nextCursor"].as_str() {
                Some(next) if !next.is_empty() => ask["cursor"] = next.into(),
                _ => return Ok(()),
            }
        }
        Err(unsure("too many pages"))
    }

    pub async fn request(&self, method: &str, params: &impl Serialize) -> Result<Value, ModelError> {
        self.request_within(method, params, REQUEST_LIMIT).await
    }

    async fn request_within(
        &self,
        method: &str,
        params: &impl Serialize,
        limit: Duration,
    ) -> Result<Value, ModelError> {
        let (sender, answer) = oneshot::channel();
        let id = self.request_and_forget(method, params);
        self.inbox.answers.borrow_mut().insert(id, sender);
        if self.inbox.stopped.get().is_some() {
            return Err(self.stopped(""));
        }
        let late = |_| {
            ModelError::other(format!(
                "the Codex CLI did not answer {method} in {} s",
                limit.as_secs()
            ))
        };
        let mut answer = timeout(limit, answer)
            .await
            .map_err(late)?
            .map_err(|_| self.stopped(""))?;
        match answer.get("error") {
            Some(error) => Err(problem(&format!("Codex {method} failed"), error, Asked::Unknown)),
            None => Ok(answer["result"].take()),
        }
    }

    /// A request whose answer nobody needs.
    pub fn request_and_forget(&self, method: &str, params: &impl Serialize) -> u64 {
        let id = self.next_id.get() + 1;
        self.next_id.set(id);
        self.send(&Request { id, method, params });
        id
    }

    pub fn send(&self, message: &impl Serialize) {
        // When it is gone the reader says so to everyone who waits.
        let _ = self.input.send(line(message));
    }

    /// What Codex says about `thread` from now on.
    pub fn listen(&self, thread: &str) -> UnboundedReceiver<Value> {
        let (sender, messages) = unbounded_channel();
        if self.inbox.stopped.get().is_none() {
            self.inbox.threads.borrow_mut().insert(thread.to_owned(), sender);
        }
        messages
    }

    pub fn stop_listening(&self, thread: &str) {
        self.inbox.threads.borrow_mut().remove(thread);
    }

    /// The error of whoever waited for a Codex that is gone.
    pub fn stopped(&self, when: &str) -> ModelError {
        let why = self.inbox.stopped.get().map_or("", String::as_str);
        let colon = if why.is_empty() { "" } else { ": " };
        ModelError::other(format!("the Codex CLI stopped{when}{colon}{why}"))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Without a runtime it is killed at once, by dropping its handle.
        if let (Some(mut child), Ok(runtime)) = (self.child.take(), Handle::try_current()) {
            runtime.spawn(async move { timeout(STOP_LIMIT, child.wait()).await });
        }
    }
}

fn line(message: &impl Serialize) -> Vec<u8> {
    let mut line = serde_json::to_vec(message).expect("text and pictures are JSON");
    line.push(b'\n');
    line
}

async fn write(mut input: ChildStdin, mut lines: UnboundedReceiver<Vec<u8>>) {
    while let Some(line) = lines.recv().await {
        if input.write_all(&line).await.is_err() {
            return;
        }
    }
}

async fn read(output: ChildStdout, errors: ChildStderr, inbox: Rc<Inbox>, replies: UnboundedSender<Vec<u8>>) {
    let errors = Job::spawn(last_lines(errors));
    let (mut output, mut bytes) = (BufReader::new(output), vec![]);
    while output.read_until(b'\n', &mut bytes).await.is_ok_and(|n| n > 0) {
        if let Ok(message) = serde_json::from_slice::<Value>(&bytes) {
            inbox.deliver(message, &replies);
        }
        bytes.clear();
    }
    let why = timeout(STOP_LIMIT, errors).await.unwrap_or_default();
    let cut = why.chars().count().saturating_sub(MAX_ERROR);
    let _ = inbox.stopped.set(why.chars().skip(cut).collect());
    inbox.answers.take();
    inbox.threads.take();
}

impl Inbox {
    fn deliver(&self, message: Value, replies: &UnboundedSender<Vec<u8>>) {
        let id = message.get("id").cloned();
        if message.get("method").is_none() {
            let waiting = id.and_then(|id| self.answers.borrow_mut().remove(&id.as_u64()?));
            if let Some(waiting) = waiting {
                let _ = waiting.send(message);
            }
            return;
        }
        let threads = self.threads.borrow();
        match (message["params"]["threadId"].as_str().and_then(|t| threads.get(t)), id) {
            (Some(reader), _) => drop(reader.send(message)),
            // It asks for something outside any turn.
            (None, Some(id)) => drop(replies.send(line(&refusal(&id)))),
            (None, None) => {}
        }
    }
}

pub fn refusal(id: &Value) -> Value {
    json!({"id": id, "error": {"code": -32601, "message": "not supported by Freefall"}})
}

/// The last lines a program wrote, when it ends.
async fn last_lines(errors: ChildStderr) -> String {
    let mut lines = BufReader::new(errors).split(b'\n');
    let mut last = VecDeque::new();
    while let Ok(Some(line)) = lines.next_segment().await {
        if last.len() == 3 {
            last.pop_front();
        }
        last.push_back(String::from_utf8_lossy(&line).trim_end().to_owned());
    }
    Vec::from(last).join(" | ")
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::{Stub, until};

    #[tokio::test(flavor = "local")]
    async fn nobody_waits_for_one_that_stopped() {
        let stub = Stub::codex("");
        stub.set("exit 1");
        let codex = super::super::find(&stub.env(), "").unwrap();
        let launch = Launch {
            args: vec!["app-server".into()],
            servers_off: vec![],
        };
        let server = Server::start(&codex, &launch, &stub.env().home()).unwrap();
        until("it stops", || server.inbox.stopped.get().is_some()).await;
        assert!(server.listen("thr_1").recv().await.is_none());
        let error = server.request("thread/start", &json!({})).await.unwrap_err();
        assert_eq!(error.to_string(), "the Codex CLI stopped");
        assert!(!server.is_running(&codex, &launch));
    }
}
