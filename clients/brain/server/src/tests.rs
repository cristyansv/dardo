//! A brain as its apps and the user's other programs meet it.

use std::convert::Infallible;
use std::io;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::connection::{Connection, Message};
use freefall_kernel::testing::{Reply, ScriptedModel};
use freefall_kernel::{Config, Job};
use freefall_protocol::media::{self, MediaKind};
use freefall_protocol::owner::{Role, proof, random_hex};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message as Frame};
use tokio_tungstenite::{WebSocketStream, client_async};

use crate::apps::Apps;
use crate::session::Shared;
use crate::session::testing::{FakeServices, jpeg};
use crate::{Brain, answering, ask, control};

struct Served {
    port: u16,
    home: TempDir,
    model: Rc<ScriptedModel>,
    _serving: Job<io::Result<Infallible>>,
}

fn brain(home: &TempDir, model: Rc<ScriptedModel>, token: Option<&str>) -> Brain {
    let config = Rc::new(Config {
        provider: "claude-code:m".into(),
        env: [("HOME".to_owned(), home.path().to_str().unwrap().to_owned())]
            .into_iter()
            .collect(),
        ..Config::default()
    });
    let services = Rc::new(FakeServices::with(model));
    Brain::new(config, services, token.map(str::to_owned)).unwrap()
}

impl Served {
    async fn start<const N: usize>(replies: [&str; N], token: Option<&str>) -> Served {
        Served::with(ScriptedModel::new(replies), token).await
    }

    async fn with(model: Rc<ScriptedModel>, token: Option<&str>) -> Served {
        let door = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = door.local_addr().unwrap().port();
        let home = tempfile::tempdir().unwrap();
        let brain = brain(&home, model.clone(), token);
        Served {
            port,
            home,
            model,
            _serving: Job::spawn(async move { brain.serve(door).await }),
        }
    }

    async fn connect(&self, path: &str) -> App {
        self.knock(path, None).await.unwrap()
    }

    async fn knock(&self, path: &str, origin: Option<&str>) -> Result<App, Error> {
        let mut request = format!("ws://127.0.0.1:{}{path}", self.port).into_client_request()?;
        if let Some(origin) = origin {
            request.headers_mut().insert("Origin", origin.parse().unwrap());
        }
        let stream = TcpStream::connect(("127.0.0.1", self.port)).await.unwrap();
        client_async(request, stream)
            .await
            .map(|(socket, _)| App { socket, frames: 0 })
    }

    async fn app(&self) -> App {
        let mut app = self.connect("/v1/session").await;
        app.say("session.create", json!({"modes": ["dry-run"], "mode": "dry-run"}))
            .await;
        app.wait("session.created").await;
        app
    }

    async fn ask(&self, request: Value) -> Result<Option<Value>, String> {
        ask(self.home.path(), self.port, request).await
    }
}

struct App {
    socket: WebSocketStream<TcpStream>,
    frames: u32,
}

impl App {
    async fn say(&mut self, kind: &str, data: Value) {
        let message = json!({"type": kind, "ts": 1.0, "data": data}).to_string();
        self.socket.send(message.into()).await.unwrap();
    }

    async fn show_screen(&mut self) {
        self.frames += 1;
        let frame = media::encode(MediaKind::ScreenFrame, 1.0, self.frames, &jpeg(self.frames as u8));
        self.socket.send(frame.into()).await.unwrap();
    }

    async fn next(&mut self) -> Frame {
        let next = timeout(Duration::from_secs(5), self.socket.next()).await;
        next.expect("the brain says nothing").unwrap().unwrap()
    }

    /// The data of the next event of a kind. Lines run on the way.
    async fn wait(&mut self, kind: &str) -> Value {
        loop {
            let Frame::Text(text) = self.next().await else {
                panic!("the brain left");
            };
            let mut event: Value = serde_json::from_str(&text).unwrap();
            if event["type"] == "computer.commands" {
                let cmd = &event["data"]["cmds"][0]["cmd_id"];
                let ran = json!({"results": [{"cmd_id": cmd, "ok": true, "at": 1.0}]});
                self.say("computer.command.results", ran).await;
                self.show_screen().await;
            }
            if event["type"] == kind {
                return event["data"].take();
            }
        }
    }

    /// Why the brain hangs up.
    async fn goodbye(&mut self) -> (u16, String) {
        match self.next().await {
            Frame::Close(Some(frame)) => (frame.code.into(), frame.reason.to_string()),
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test(flavor = "local")]
async fn an_app_gets_its_task_done() {
    let brain = Served::start(["press tab\ndone \"moved on\"\n"], None).await;
    let mut app = brain.connect("/v1/session").await;
    app.say("session.create", json!({"modes": ["dry-run"], "mode": "dry-run"}))
        .await;
    let created = app.wait("session.created").await;
    assert!(created["session"].as_str().unwrap().starts_with("s_"));
    assert_eq!(
        (&created["provider"], created.get("owner_proof")),
        (&json!("claude-code:m"), None)
    );
    assert_eq!(app.wait("computer.label.updated").await["label"], "Listening");
    app.show_screen().await;
    app.say("input.text.append", json!({"text": "go to the next field"}))
        .await;
    assert_eq!(app.wait("computer.commands").await["cmds"][0]["line"], "press tab");
    while app.wait("task.updated").await["state"] != "done" {}
    assert!(brain.model.prompt(0).contains("go to the next field"));
}

#[tokio::test(flavor = "local")]
async fn an_app_in_the_same_program_needs_no_socket() {
    let home = tempfile::tempdir().unwrap();
    let brain = brain(&home, ScriptedModel::new([""; 0]), None);
    let (mut app, end) = Connection::pair();
    let served = Job::spawn(async move { brain.attend(end).await });
    let say = |kind: &str, data: Value| Message::Text(json!({"type": kind, "ts": 1.0, "data": data}).to_string());
    let mut event = async || match app.heard.recv().await? {
        Message::Text(text) => serde_json::from_str::<Value>(&text).ok(),
        Message::Media(_) => None,
    };
    // It is the user's own, so they can give it the mouse and the keyboard.
    let drive = json!({"modes": ["drive"], "mode": "drive", "drive_consent": true});
    app.told.send(say("session.create", drive)).unwrap();
    assert_eq!(event().await.unwrap()["type"], "session.created");
    assert_eq!(event().await.unwrap()["type"], "computer.label.updated");
    app.told.send(Message::Media(vec![1, 2, 3])).unwrap();
    assert_eq!(event().await.unwrap()["data"]["code"], "bad_event");
    drop(app.told);
    assert_eq!(served.await, Ok(()));
    assert_eq!(event().await, None);
}

#[tokio::test(flavor = "local")]
async fn a_message_nobody_understands_ends_nothing() {
    let brain = Served::start([], None).await;
    let mut app = brain.app().await;
    for (kind, data) in [
        ("task.finish", json!({"task_id": 5})),
        ("nonsense", json!({})),
        ("session.create", json!({"modes": [], "mode": "dry-run"})),
        ("input.text.append", json!({"text": 5})),
        ("ax.elements", json!({"table": "t", "frame_seq": 1, "frame": [1, 1]})),
    ] {
        app.say(kind, data).await;
        assert_eq!(app.wait("error").await["code"], "bad_event", "{kind}");
    }
    for media in [vec![1, 2, 3], media::encode(MediaKind::AudioIn, 1.0, 1, &[1, 2, 3])] {
        app.socket.send(media.into()).await.unwrap();
        assert_eq!(app.wait("error").await["code"], "bad_event");
    }
    app.say("input.audio.end", json!({})).await;
    assert_eq!(app.wait("error").await["code"], "audio_empty");
}

#[tokio::test(flavor = "local")]
async fn only_an_app_that_introduces_itself_gets_in() {
    let brain = Served::start([], None).await;
    let policy = 1008;
    let mut lost = brain.connect("/v1/other").await;
    assert_eq!(lost.goodbye().await, (policy, "expected /v1/session".into()));
    let web_page = brain.knock("/v1/session", Some("https://example.com")).await;
    assert!(matches!(web_page, Err(Error::Http(refusal)) if refusal.status() == 403));
    for (kind, data) in [
        ("client.state", json!({"held": [], "pointer": {"x": 0, "y": 0}})),
        ("session.create", json!({})),
        ("session.create", json!({"modes": ["drive"], "mode": "drive"})),
    ] {
        let mut app = brain.connect("/v1/session").await;
        app.say(kind, data).await;
        let (code, why) = app.goodbye().await;
        assert_eq!((code, &why[..]), (policy, "invalid session.create or missing consent"));
    }
}

#[tokio::test(flavor = "local")]
async fn a_brain_with_an_owner_serves_nobody_else() {
    let token = random_hex().unwrap();
    let brain = Served::start([], Some(&token)).await;
    let nonce = random_hex().unwrap();
    let introduce = |token: &str| {
        json!({
            "modes": ["dry-run"], "mode": "dry-run",
            "owner_nonce": nonce, "owner_proof": proof(token, Role::App, &nonce),
        })
    };
    let mut stranger = brain.connect("/v1/session").await;
    stranger.say("session.create", introduce("something else")).await;
    let goodbye = stranger.goodbye().await;
    assert_eq!(goodbye, (1008, "this brain serves only the app that started it".into()));
    let mut app = brain.connect("/v1/session").await;
    app.say("session.create", introduce(&token)).await;
    let created = app.wait("session.created").await;
    assert_eq!(created["owner_proof"], json!(proof(&token, Role::Brain, &nonce)));
}

#[tokio::test(flavor = "local")]
async fn what_an_app_was_doing_ends_when_it_leaves() {
    let endless = Reply {
        before_first: Duration::from_secs(600),
        ..Reply::from("done\n")
    };
    let brain = Served::with(ScriptedModel::new([endless, "done\n".into()]), None).await;
    let mut app = brain.app().await;
    app.show_screen().await;
    app.say("input.text.append", json!({"text": "wait"})).await;
    while app.wait("task.updated").await["state"] != "active" {}
    assert_eq!(
        brain.ask(json!({"op": "tasks"})).await.unwrap().unwrap()[0]["state"],
        "active"
    );
    drop(app);
    while brain.ask(json!({"op": "tasks"})).await.unwrap().is_some() {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(flavor = "local")]
async fn other_programs_reach_the_session_of_the_app() {
    let brain = Served::start(["done \"it is open\"\n"], None).await;
    assert_eq!(brain.ask(json!({"op": "observe"})).await, Ok(None));
    let mut app = brain.app().await;
    let another = brain.home.path().join(".freefall/control-9.sock");
    std::fs::write(another, "").unwrap();
    assert_eq!(
        answering(brain.home.path()).await,
        [brain.port],
        "the other one is over"
    );
    app.show_screen().await;
    let screen = brain.ask(json!({"op": "observe"})).await.unwrap().unwrap();
    assert_eq!((&screen["seq"], &screen["label"]), (&json!(1), &json!("Listening")));
    let unknown = brain.ask(json!({"op": "erase"})).await.unwrap_err();
    assert!(unknown.contains("unknown variant `erase`"), "{unknown}");
    let started = brain
        .ask(json!({"op": "run_task", "text": "open it"}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (&started["state"], &started["origin"]),
        (&json!("active"), &json!("model"))
    );
    while app.wait("task.updated").await["state"] != "done" {}
    let status = json!({"op": "task_status", "id": started["task_id"]});
    assert_eq!(
        brain.ask(status).await.unwrap().unwrap()["notes"],
        json!(["it is open"])
    );
    let _second = brain.app().await;
    let refused = brain.ask(json!({"op": "observe"})).await.unwrap_err();
    assert_eq!(refused, "connect only one app for MCP control");
}

#[tokio::test(flavor = "local")]
async fn a_request_needs_the_token_where_anybody_can_connect() {
    let shared = Shared {
        config: Rc::default(),
        services: Rc::new(FakeServices::with(ScriptedModel::new([""; 0]))),
        ids: Rc::default(),
    };
    let apps = Apps::new(shared, None);
    for (request, answer) in [
        (json!({"op": "tasks"}), json!({"error": "unauthorized"})),
        (
            json!({"op": "tasks", "token": "guess"}),
            json!({"error": "unauthorized"}),
        ),
        (json!({"op": "tasks", "token": "secret"}), json!({"offline": true})),
    ] {
        let (mut program, brain) = duplex(1024);
        program.write_all(format!("{request}\n").as_bytes()).await.unwrap();
        control::attend(&apps, brain, Some("secret")).await;
        let mut told = String::new();
        program.read_to_string(&mut told).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&told).unwrap(), answer);
    }
}
