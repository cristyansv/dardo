//! What the tests of a session share: an app that runs every line and shows
//! the screen after it, and the models behind the session.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::convert::Infallible;
use std::rc::Rc;
use std::time::Duration;

use freefall_data::{Entry, Record};
use freefall_kernel::connection::Message;
use freefall_kernel::speech::Samples;
use freefall_kernel::testing::{ScriptedDecider, ScriptedModel, ScriptedRecognizer};
use freefall_kernel::{Config, Conversation, Frame, Job, Model, ModelError, Recognizer, StreamTiming, Tokens};
use freefall_live::Finder;
use freefall_picture::Picture;
use freefall_planner::{AppNotes, Ids, Journal};
use freefall_protocol::brain::Unread;
use freefall_protocol::media::decode;
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use futures_util::stream::LocalBoxStream;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::watch;
use tokio::time::{Instant, sleep, sleep_until};

use super::workplace::Workplace;
use super::{Session, Shared};
use crate::services::{Call, Judge, LiveParts, Services};

pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 96;

/// A screen of one gray.
pub fn jpeg(level: u8) -> Vec<u8> {
    let rgb = vec![level; WIDTH * HEIGHT * 3];
    let picture = Picture {
        width: WIDTH,
        height: HEIGHT,
        rgb,
    };
    picture.to_jpeg(80)
}

pub struct FakeServices {
    pub model: RefCell<Rc<dyn Model>>,
    /// The one that is kept running, if there is one, and how long its program
    /// takes to start.
    pub kept: RefCell<Option<Rc<ScriptedModel>>>,
    pub starts_in: Cell<Duration>,
    pub decider: Rc<ScriptedDecider>,
    pub speech: Rc<ScriptedRecognizer>,
    pub call: Rc<FakeCall>,
    /// What the live conversation got.
    pub finder: RefCell<Option<Finder>>,
    /// The specs it was asked for.
    pub asked: RefCell<Vec<String>>,
    pub tokens: watch::Sender<Tokens>,
    /// It is off until a test wants one.
    pub record: Rc<Record>,
    _data: TempDir,
}

impl FakeServices {
    pub fn with(model: Rc<dyn Model>) -> FakeServices {
        let data = tempfile::tempdir().unwrap();
        FakeServices {
            model: RefCell::new(model),
            kept: RefCell::default(),
            starts_in: Cell::default(),
            decider: Rc::default(),
            speech: ScriptedRecognizer::saying([]),
            call: Rc::default(),
            finder: RefCell::default(),
            asked: RefCell::default(),
            tokens: watch::Sender::default(),
            record: Rc::new(Record::in_folder(data.path())),
            _data: data,
        }
    }
}

impl Services for FakeServices {
    fn model(&self, spec: &str) -> Result<Rc<dyn Model>, String> {
        self.asked.borrow_mut().push(spec.to_owned());
        Ok(self.model.borrow().clone())
    }

    fn conversation(&self, _: &str, _: &str) -> Option<Box<dyn Conversation>> {
        let model = self.kept.borrow().clone()?;
        Some(Box::new(Starting {
            model,
            until: Instant::now() + self.starts_in.get(),
        }))
    }

    /// As in the program, the offline words are nobody to ask.
    fn decider(&self, spec: &str) -> Judge {
        self.asked.borrow_mut().push(spec.to_owned());
        match spec {
            "local" => Ok(None),
            "acme" => Err("unknown decider 'acme'".into()),
            _ => Ok(Some(self.decider.clone())),
        }
    }

    fn speech(&self) -> Rc<dyn Recognizer> {
        self.speech.clone()
    }

    fn live<'a>(&'a self, _: &'a str, parts: LiveParts) -> LocalBoxFuture<'a, Result<Box<dyn Call>, String>> {
        self.finder.replace(Some(parts.finder));
        Box::pin(async {
            sleep(self.call.starts_in.get()).await;
            match self.call.fails.take() {
                Some(why) => Err(why),
                None => Ok(Box::new(Caller(self.call.clone())) as Box<dyn Call>),
            }
        })
    }

    fn app_notes(&self, app: &str) -> Option<AppNotes> {
        Some(AppNotes {
            app: app.to_owned(),
            lines: vec![format!("a note for {app}")],
        })
    }

    fn journal(&self, _: &str) -> Rc<dyn Journal> {
        Rc::new(())
    }

    fn record(&self) -> Rc<Record> {
        self.record.clone()
    }

    fn tokens(&self) -> watch::Receiver<Tokens> {
        self.tokens.subscribe()
    }
}

/// A model whose program begins to start when it is made, and answers after that.
struct Starting {
    model: Rc<ScriptedModel>,
    until: Instant,
}

impl Conversation for Starting {
    fn name(&self) -> &str {
        Conversation::name(&self.model)
    }

    fn ready(&mut self) -> LocalBoxFuture<'_, Result<bool, ModelError>> {
        self.model.ready()
    }

    fn ask<'a>(
        &'a mut self,
        text: &'a str,
        images: &'a [Rc<Frame>],
        timing: &'a StreamTiming,
    ) -> LocalBoxStream<'a, Result<String, ModelError>> {
        let (model, until) = (&mut self.model, self.until);
        let reply = async move {
            if until > Instant::now() {
                sleep_until(until).await;
            }
            model.ask(text, images, timing)
        };
        Box::pin(reply.flatten_stream())
    }
}

/// A live conversation in which nobody says anything.
#[derive(Default)]
pub struct FakeCall {
    pub starts_in: Cell<Duration>,
    /// Why the next one does not begin.
    pub fails: RefCell<Option<String>>,
    /// How much sound came in each piece.
    pub heard: RefCell<Vec<usize>>,
    pub stops: Cell<usize>,
    pub at_work: Cell<bool>,
    pub ended: Cell<usize>,
    /// The other side hangs up: why.
    pub hangs_up: RefCell<Option<tokio::sync::oneshot::Receiver<String>>>,
}

struct Caller(Rc<FakeCall>);

impl Call for Caller {
    fn hear(&self, samples: Samples) {
        self.0.heard.borrow_mut().push(samples.len());
    }

    fn stop(&self) {
        self.0.stops.set(self.0.stops.get() + 1);
    }

    fn is_at_work(&self) -> bool {
        self.0.at_work.get()
    }

    fn provider(&self) -> Option<&str> {
        self.0.hangs_up.borrow().as_ref().map(|_| "gemini-live:other")
    }

    fn fps(&self) -> Option<f64> {
        self.0.hangs_up.borrow().as_ref().map(|_| 1.0)
    }

    fn ended(&self) -> LocalBoxFuture<'static, String> {
        match self.0.hangs_up.take() {
            Some(why) => Box::pin(async { why.await.unwrap() }),
            None => Box::pin(std::future::pending()),
        }
    }
}

impl Drop for Caller {
    fn drop(&mut self) {
        self.0.ended.set(self.0.ended.get() + 1);
    }
}

/// What the app is told: the event and its data.
pub fn event(message: Message) -> (String, Value) {
    let text = match message {
        Message::Text(text) => text,
        Message::Media(bytes) => {
            let (kind, _, n, payload) = decode(&bytes).unwrap();
            return (format!("{kind:?}"), json!([n, payload]));
        }
    };
    let mut event: Value = serde_json::from_str(&text).unwrap();
    (event["type"].as_str().unwrap().to_owned(), event["data"].take())
}

/// The app at the other end.
pub struct App {
    place: Rc<Workplace>,
    /// Everything the brain sent: the event and its data.
    heard: RefCell<Vec<(String, Value)>>,
    /// How the next lines end; they work once these are used up.
    pub fails: RefCell<VecDeque<&'static str>>,
    /// What a line was to send stays in its field.
    pub stays_unsent: Cell<bool>,
    /// What became of a text that a line sent to a program in a terminal.
    pub unread: Cell<Option<Unread>>,
    /// How long a line takes, and then the screen to show what it did.
    pub takes: Cell<Duration>,
    pub draws_in: Cell<Duration>,
    /// What it says is at every place, and what has the keys. `None`: it does
    /// not answer.
    pub there: RefCell<Option<Value>>,
    pub focused: RefCell<Option<Value>>,
    /// What has the keys after the next click, when that is something else.
    pub clicked: RefCell<Option<Value>>,
    /// The apps that `open` finds by their name.
    pub apps: RefCell<Vec<&'static str>>,
    /// How long it takes to say so.
    pub tells_in: Cell<Duration>,
    /// What a line opens does not come to the front.
    pub stays_behind: Cell<bool>,
    /// The user says yes to every question, as soon as they see it.
    pub says_yes: Cell<bool>,
    frames: Cell<u32>,
}

impl App {
    pub fn show_screen(&self) {
        let n = self.frames.get() + 1;
        self.frames.set(n);
        self.place.screen.show(f64::from(n), n, &jpeg(n as u8)).unwrap();
    }

    async fn run(self: Rc<Self>, mut events: UnboundedReceiver<Message>) {
        while let Some(message) = events.recv().await {
            let (kind, data) = event(message);
            self.heard.borrow_mut().push((kind.clone(), data.clone()));
            if kind == "computer.commands" {
                let stays = self.stays_unsent.get() && data["cmds"][0]["sends"] == true;
                let error = self.fails.borrow_mut().pop_front().or(stays.then_some("still_there"));
                sleep(self.takes.get()).await;
                if data["cmds"][0]["line"]
                    .as_str()
                    .is_some_and(|line| line.starts_with("click "))
                    && let Some(field) = self.clicked.take()
                {
                    self.focused.replace(Some(field));
                }
                let behind = self.stays_behind.get().then(|| json!({"stayed_behind": true}));
                let observed = self.unread.get().map(|_| json!({"unread": true})).or(behind);
                let result = json!({
                    "cmd_id": data["cmds"][0]["cmd_id"], "ok": error.is_none(), "at": 1.0, "error": error,
                    "observed": observed,
                });
                let results = serde_json::from_value(json!({"results": [result]})).unwrap();
                self.place.client.ran(results);
                sleep(self.draws_in.get()).await;
                self.show_screen();
            }
            if kind == "ax.query" && data["unread"] == true {
                let told = json!({"query_id": data["query_id"], "elements": [], "unread": self.unread.get()});
                self.place.client.listed(serde_json::from_value(told).unwrap());
            } else if kind == "ax.query" {
                sleep(self.tells_in.get()).await;
                let one = |element: &RefCell<Option<Value>>| element.borrow().clone().map(|element| vec![element]);
                let elements = match data["opens"].as_str() {
                    Some(name) => {
                        let is_there = self.apps.borrow().contains(&name);
                        Some(Vec::from_iter(is_there.then(|| named("AXApplication", name))))
                    }
                    None if data["focus"] == true => one(&self.focused),
                    None => one(&self.there),
                };
                if let Some(elements) = elements {
                    let told = json!({"query_id": data["query_id"], "elements": elements});
                    self.place.client.listed(serde_json::from_value(told).unwrap());
                }
            }
            if kind == "confirm.request" && self.says_yes.get() {
                let yes = json!({"confirm_id": data["confirm_id"], "approved": true});
                self.place.client.confirmed(serde_json::from_value(yes).unwrap());
            }
        }
    }

    /// Every event and its data, in order.
    pub fn events(&self) -> Vec<(String, Value)> {
        self.heard.borrow().clone()
    }

    /// The data of every event of a kind, in order.
    pub fn heard(&self, kind: &str) -> Vec<Value> {
        let heard = self.heard.borrow();
        heard
            .iter()
            .filter(|(k, _)| k == kind)
            .map(|(_, data)| data.clone())
            .collect()
    }

    /// One field of each of them.
    pub fn values(&self, kind: &str, field: &str) -> Vec<String> {
        let text = |data: Value| data[field].as_str().unwrap_or_default().to_owned();
        self.heard(kind).into_iter().map(text).collect()
    }

    pub fn labels(&self) -> Vec<String> {
        self.values("computer.label.updated", "label")
    }

    /// The lines it was told to run.
    pub fn lines(&self) -> Vec<String> {
        let line = |data: Value| data["cmds"][0]["line"].as_str().unwrap().to_owned();
        self.heard("computer.commands").into_iter().map(line).collect()
    }
}

/// The scripted decider judges.
pub fn judged() -> Config {
    Config {
        decider: "scripted".into(),
        ..Config::default()
    }
}

/// Without a decider: only the words of a line and of what was asked say how
/// risky it is.
pub fn judged_by_words() -> Config {
    Config {
        decider: "local".into(),
        ..Config::default()
    }
}

/// Each line of an order, with what came of it.
pub fn came(order: &Entry) -> Vec<String> {
    let did = json!(order.did);
    let how = |did: &Value| format!("{}: {}", did["line"], did["how"]).replace('"', "");
    did.as_array().unwrap().iter().map(how).collect()
}

/// An element as the app names it, at the top of the screen.
pub fn named(role: &str, title: &str) -> Value {
    json!({"role": role, "title": title, "x": 0, "y": 0, "w": 128, "h": 40})
}

/// A session and its app.
pub struct World {
    pub session: Rc<Session>,
    pub place: Rc<Workplace>,
    pub app: Rc<App>,
    pub services: Rc<FakeServices>,
    /// Of the user, for the lock file.
    pub home: TempDir,
    _app: Job<()>,
    _work: Job<Infallible>,
}

impl World {
    /// `asked`: what differs from an ordinary dry run in `session.create`.
    pub fn new(asked: Value, model: Rc<dyn Model>) -> World {
        World::with(asked, model, judged())
    }

    pub fn with(asked: Value, model: Rc<dyn Model>, config: Config) -> World {
        World::build(asked, model, config, true).shown()
    }

    /// Of an app that is not of this program.
    pub fn from_outside(asked: Value, config: Config) -> World {
        World::build(asked, ScriptedModel::new([""; 0]), config, false).shown()
    }

    /// The app has just begun, and there was no picture yet. Nothing has to be
    /// asked of a model.
    pub fn unseen(asked: Value) -> World {
        World::build(asked, ScriptedModel::new([""; 0]), judged_by_words(), true)
    }

    fn shown(self) -> World {
        self.app.show_screen();
        self
    }

    fn build(asked: Value, model: Rc<dyn Model>, config: Config, ours: bool) -> World {
        let home = tempfile::tempdir().unwrap();
        let variable = ("HOME".to_owned(), home.path().to_str().unwrap().to_owned());
        let services = Rc::new(FakeServices::with(model));
        // One that needs no key, unless the test names another.
        let provider = match config.provider == Config::default().provider {
            true => "claude-code:m".into(),
            false => config.provider.clone(),
        };
        let shared = Shared {
            version: "1.2.3",
            config: Rc::new(Config {
                provider,
                env: [variable].into_iter().collect(),
                ..config
            }),
            services: services.clone(),
            ids: Ids::default(),
        };
        let mut create = json!({
            "mode": "dry-run", "modes": ["dry-run", "background", "drive", "guide"], "drive_consent": true,
        });
        let asked = asked.as_object().unwrap().clone();
        create.as_object_mut().unwrap().extend(asked);
        let create = serde_json::from_value(create).unwrap();
        let (out, mut events) = unbounded_channel();
        let (session, wishes) = Session::open(create, ours, &shared, out).unwrap();
        // The greeting.
        while events.try_recv().is_ok() {}
        let session = Rc::new(session);
        let place = session.place.clone();
        let app = Rc::new(App {
            place: place.clone(),
            heard: RefCell::default(),
            fails: RefCell::default(),
            stays_unsent: Cell::default(),
            stays_behind: Cell::default(),
            unread: Cell::default(),
            takes: Cell::new(Duration::from_millis(5)),
            draws_in: Cell::default(),
            there: RefCell::default(),
            focused: RefCell::default(),
            clicked: RefCell::default(),
            apps: RefCell::default(),
            tells_in: Cell::default(),
            says_yes: Cell::default(),
            frames: Cell::default(),
        });
        let working = session.clone();
        World {
            _app: Job::spawn(app.clone().run(events)),
            _work: Job::spawn(async move { working.work(wishes).await }),
            session,
            place,
            app,
            services,
            home,
        }
    }

    /// With a model that plays these replies.
    pub fn planning<const N: usize>(asked: Value, replies: [&str; N]) -> (World, Rc<ScriptedModel>) {
        let model = ScriptedModel::new(replies);
        (World::new(asked, model.clone()), model)
    }

    /// What the user ordered and is over, when they want a record of it.
    pub fn orders(&self) -> Vec<Entry> {
        self.services.record.all().unwrap()
    }

    /// An event of the app, and what comes of it in the next moment.
    pub async fn say(&self, kind: &str, data: Value) {
        let event = json!({"type": kind, "ts": 1.0, "data": data});
        self.session.read(&event.to_string());
        sleep(Duration::from_millis(1)).await;
    }
}
