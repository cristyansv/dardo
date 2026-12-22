//! What the tests of this crate and of the two programs share.

use std::collections::VecDeque;
use std::fs;
use std::path::Path;

use freefall::Settings;
use freefall_kernel::Config;
use freefall_kernel::config::Env;
use freefall_kernel::connection::{Connection, Message};
use freefall_lines::{Command, Parsed, parse_line};
use freefall_protocol::Label;
use freefall_protocol::media::decode;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::args::Args;
use crate::fakes::FAKE_SIZE;
use crate::link::Link;
use crate::runner::{System, run};
use crate::terminal::Terminal;

/// A line as it is read for a picture of the fake screen.
pub fn command(line: &str) -> Command {
    let [width, height] = FAKE_SIZE.map(|side| Some(i64::from(side)));
    match parse_line(line, width, height, 0, None, false) {
        Some(Parsed::Command(line)) => line,
        other => panic!("{line}: {other:?}"),
    }
}

/// The environment of somebody without any settings, whose files are in
/// `home`.
pub fn env(home: &Path, more: &[(&str, &str)]) -> Env {
    let home = home.to_str().expect("a folder with a plain name");
    let homes = ["HOME", "USERPROFILE"].map(|name| (name, home));
    let all = homes.iter().chain(more);
    all.map(|(name, value)| (name.to_string(), value.to_string())).collect()
}

/// Of a brain that works without a model, a key or the network.
pub fn quiet(home: &Path) -> Config {
    let settings = Settings::default()
        .with("provider", "fake:demo")
        .with("decider", "local");
    let settings = settings.with("stt", "off").with("live_provider", "off");
    settings.load(env(home, &[])).expect("these settings are right")
}

/// The other end of a [`Link`]: it says what a test says, and tells what the
/// session told it.
pub struct FakeBrain(Connection);

impl FakeBrain {
    pub fn start() -> (Link, FakeBrain) {
        let (ours, its) = Connection::pair();
        (Link::to(ours).expect("a runtime"), FakeBrain(its))
    }

    pub fn say(&self, kind: &str, data: Value) {
        let event = json!({"type": kind, "id": "e", "session": "s", "ts": 0.0, "data": data});
        self.0
            .told
            .send(Message::Text(event.to_string()))
            .expect("a session that listens");
    }

    /// Lines about the picture with that number.
    pub fn ask_for(&self, lines: &[&str], picture: u32) {
        let lines: Vec<Value> = lines
            .iter()
            .enumerate()
            .map(|(n, line)| json!({"cmd_id": n.to_string(), "line": line, "frame_seq": picture}))
            .collect();
        self.say("computer.commands", json!({ "cmds": lines }));
    }

    pub fn label(&self, label: Label) {
        self.say("computer.label.updated", json!({"label": label.as_str()}));
    }

    /// What it was told since it was last asked: the name of the event and
    /// its data, and `picture` with its number.
    pub fn heard(&mut self) -> Vec<(String, Value)> {
        let mut all = vec![];
        while let Ok(message) = self.0.heard.try_recv() {
            all.push(match message {
                Message::Text(text) => {
                    let mut event: Value = serde_json::from_str(&text).expect("an event");
                    let kind = event["type"].as_str().expect("its name").to_owned();
                    (kind, event["data"].take())
                }
                Message::Media(bytes) => {
                    let (_, _, number, _) = decode(&bytes).expect("a picture");
                    ("picture".into(), number.into())
                }
            });
        }
        all
    }

    /// The data of the events with that name among what it was told since it
    /// was last asked.
    pub fn told(&mut self, kind: &str) -> Vec<Value> {
        let all = self.heard().into_iter();
        all.filter(|(name, _)| name == kind).map(|(_, data)| data).collect()
    }
}

/// Somebody at a terminal who gives these answers, one after another, and
/// then is gone.
pub struct Script {
    answers: VecDeque<String>,
    pub asked: Vec<String>,
    pub told: Vec<String>,
}

impl Script {
    pub fn new<'a>(answers: impl IntoIterator<Item = &'a str>) -> Script {
        Script {
            answers: answers.into_iter().map(String::from).collect(),
            asked: vec![],
            told: vec![],
        }
    }
}

impl Terminal for Script {
    fn ask(&mut self, question: &str) -> Option<String> {
        self.asked.push(question.into());
        self.answers.pop_front()
    }

    fn tell(&mut self, words: &str) {
        self.told.push(words.into());
    }
}

/// A computer with no settings, where the whole program runs with its real
/// brain and a model that gives these replies, one after another, for every
/// task.
pub struct Computer {
    pub home: TempDir,
}

impl Computer {
    pub fn new(replies: &[&str]) -> Computer {
        let home = tempfile::tempdir().expect("a folder");
        fs::write(home.path().join("script"), replies.join("\n---\n")).expect("a file in it");
        Computer { home }
    }

    pub fn run(&self, system: &System, given: &[&str], user: &mut Script) -> Result<(), String> {
        let offline = ["--decider", "local", "--provider", "fake:script"];
        let args: Vec<String> = offline.iter().chain(given).map(|arg| arg.to_string()).collect();
        let script = self.home.path().join("script");
        let script = script.to_str().expect("a folder with a plain name");
        let env = env(self.home.path(), &[("FREEFALL_FAKE_SCRIPT_FILE", script)]);
        run(system, Args::read(&args)?, &env, user)
    }
}
