//! The adapters that the settings name.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use freefall_data::{Notes, Record, RunLog, TokensToday};
use freefall_http::Http;
use freefall_kernel::config::ConfigError;
use freefall_kernel::{Config, Conversation, Model, Recognizer, Tokens, split_spec};
use freefall_models::counted::{Count, Counted};
use freefall_planner::{AppNotes, Journal};
use freefall_server::{Call, Judge, LiveParts, Services};
use freefall_speech::push_to_talk;
use futures_util::future::LocalBoxFuture;
use tokio::sync::watch;

use crate::live;

pub struct Adapters {
    config: Rc<Config>,
    http: Http,
    speech: Rc<dyn Recognizer>,
    /// The next task finds the process that Claude Code started ahead: one
    /// for each job, because it starts with the instructions of that job.
    claude_code: RefCell<HashMap<String, Rc<dyn Model>>>,
    tokens: Rc<TokensToday>,
    count: Count,
    record: Rc<Record>,
}

impl Adapters {
    pub fn new(config: Rc<Config>) -> Adapters {
        let http = Http::new();
        let tokens = Rc::new(TokensToday::in_folder(&config.data_dir));
        let sum = tokens.clone();
        Adapters {
            record: Rc::new(Record::in_folder(&config.data_dir)),
            speech: push_to_talk(&config, &http),
            config,
            http,
            claude_code: RefCell::default(),
            tokens,
            count: Rc::new(move |used| sum.add(used)),
        }
    }

    fn model_for(&self, job: &str, spec: &str) -> Result<Rc<dyn Model>, ConfigError> {
        let make = || -> Result<Rc<dyn Model>, ConfigError> {
            let model = freefall_models::make(spec, &self.config, &self.http)?;
            Ok(Rc::new(Counted::new(model, self.count.clone())))
        };
        if split_spec(spec).0 != "claude-code" {
            return make();
        }
        let mut kept = self.claude_code.borrow_mut();
        if let Some(model) = kept.get(job) {
            return Ok(model.clone());
        }
        let model = make()?;
        kept.insert(job.into(), model.clone());
        Ok(model)
    }
}

impl Services for Adapters {
    fn model(&self, spec: &str) -> Result<Rc<dyn Model>, String> {
        self.model_for(spec, spec).map_err(|e| e.to_string())
    }

    fn conversation(&self, spec: &str, system: &str) -> Option<Box<dyn Conversation>> {
        let system = system.to_owned();
        live::conversation(spec, move || system.clone(), &self.config, &self.count)
    }

    fn decider(&self, spec: &str) -> Judge {
        let model = |model: &str| self.model_for(spec, model);
        let judge = freefall_decide::make(spec, &self.config, &self.http, model).map_err(|e| e.to_string())?;
        Ok(judge.filter(|_| self.config.missing_key(spec).is_none()))
    }

    fn speech(&self) -> Rc<dyn Recognizer> {
        self.speech.clone()
    }

    fn live<'a>(&'a self, spec: &'a str, parts: LiveParts) -> LocalBoxFuture<'a, Result<Box<dyn Call>, String>> {
        Box::pin(live::call(spec, parts, &self.config, &self.http, &self.count))
    }

    fn app_notes(&self, app: &str) -> Option<AppNotes> {
        Notes::in_folder(&self.config.data_dir).for_app(app)
    }

    fn journal(&self, session: &str) -> Rc<dyn Journal> {
        match self.config.log_sessions {
            true => Rc::new(RunLog::start(&self.config.runs_dir, session)),
            false => Rc::new(()),
        }
    }

    fn record(&self) -> Rc<Record> {
        self.record.clone()
    }

    fn tokens(&self) -> watch::Receiver<Tokens> {
        self.tokens.follow()
    }
}

#[cfg(test)]
mod tests {
    use freefall_kernel::decider::Kind;
    use freefall_kernel::{Message, Observation, Question, Role, StreamTiming, Turn};
    use futures_util::StreamExt;
    use serde_json::json;

    use super::*;

    fn adapters(env: &[(&str, &str)]) -> Adapters {
        Adapters::new(Rc::new(Config {
            env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            ..Config::default()
        }))
    }

    #[test]
    fn only_claude_code_is_kept_between_tasks() {
        let adapters = adapters(&[]);
        let same = |spec| Rc::ptr_eq(&adapters.model(spec).unwrap(), &adapters.model(spec).unwrap());
        assert!(same("claude-code:claude-opus-5-6"));
        // It holds the conversation of its task.
        assert!(!same("chatgpt:gpt-6"));
        assert!(adapters.model("acme:x").is_err());
    }

    #[test]
    fn only_claude_code_goes_on_with_a_conversation() {
        let adapters = adapters(&[]);
        let name = |spec| adapters.conversation(spec, "SYS").map(|it| it.name().to_owned());
        assert_eq!(name("claude-code:m").as_deref(), Some("claude-code:m"));
        assert_eq!(name("openai:gpt-6-luna"), None);
    }

    #[test]
    fn a_judge_that_cannot_answer_is_not_asked() {
        let judges = |env: &[(&str, &str)], spec| adapters(env).decider(spec).unwrap().is_some();
        assert!(judges(&[("OPENAI_API_KEY", "x")], "openai:gpt-6-luna"));
        assert!(!judges(&[], "openai:gpt-6-luna"));
        assert!(!judges(&[], "local"));
        let unknown = adapters(&[]).decider("opnai").err().unwrap();
        assert!(unknown.starts_with("unknown decider 'opnai'"), "{unknown}");
    }

    /// Claude Code starts with the instructions of one job.
    #[test]
    fn a_judge_does_not_take_the_process_of_the_planner() {
        let adapters = adapters(&[]);
        for _ in 0..2 {
            adapters.model("claude-code:m").unwrap();
            assert!(adapters.decider("structured:claude-code:m").unwrap().is_some());
        }
        assert_eq!(adapters.claude_code.borrow().len(), 2);
    }

    /// A Claude Code that reads 3004 tokens with each question. It would cost
    /// 398 millionths of a dollar.
    #[cfg(unix)]
    fn claude(home: &std::path::Path) -> String {
        use std::os::unix::fs::PermissionsExt;
        let usage = json!({"input_tokens": 4, "cache_read_input_tokens": 3000, "output_tokens": 9});
        let said = |event| json!({"type": "stream_event", "event": event});
        let reply = [
            json!({"type": "system", "subtype": "init", "tools": [], "mcp_servers": []}),
            said(json!({"type": "message_start", "message": {"model": "claude-sonnet-5-6", "usage": usage}})),
            said(json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "done"}})),
            said(json!({"type": "message_stop"})),
            json!({"type": "result", "is_error": false, "result": "done"}),
        ];
        let reply = reply.map(|line| format!("echo '{line}'")).join("\n");
        let path = home.join("claude");
        std::fs::write(&path, format!("#!/bin/sh\nwhile read -r _; do\n{reply}\ndone\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.to_str().unwrap().into()
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "local")]
    async fn whoever_asks_a_model_adds_to_the_tokens_of_today() {
        let home = tempfile::tempdir().unwrap();
        let config = Rc::new(Config {
            data_dir: home.path().join("data"),
            env: [("FREEFALL_CLAUDE_BIN".into(), claude(home.path()))]
                .into_iter()
                .collect(),
            ..Config::default()
        });
        let adapters = Adapters::new(config.clone());
        let (today, timing) = (adapters.tokens(), StreamTiming::start());
        let read = || today.borrow().input;
        assert_eq!(read(), 0);

        let task = adapters.model("claude-code:m").unwrap();
        let messages = [Message::new(Role::User, "go")];
        let turn = Turn {
            messages: &messages,
            images: &[],
            max_tokens: 9,
            timing: &timing,
        };
        assert_eq!(task.stream(turn).count().await, 1);
        assert_eq!(read(), 3004);

        let mut live = adapters.conversation("claude-code:m", "SYS").unwrap();
        live.ready().await.unwrap();
        assert_eq!(live.ask("go", &[], &timing).count().await, 1);
        assert_eq!(read(), 2 * 3004);

        let judge = adapters.decider("structured:claude-code:m").unwrap().unwrap();
        let question = Question {
            name: "safe".into(),
            kind: Kind::Predicate,
            instructions: "Is it?".into(),
        };
        let about = Observation {
            text: "It opens a window.",
            images: &[],
            state: None,
        };
        assert!(judge.decide(&[question], about).await.is_err(), "that is no judgment");
        assert_eq!(read(), 3 * 3004);

        drop((task, live, judge, adapters));
        let next = Adapters::new(config);
        let tokens = *next.tokens().borrow();
        assert_eq!((tokens.input, tokens.microdollars), (3 * 3004, 3 * 398));
    }

    #[test]
    fn notes_and_logs_are_in_the_folders_of_the_settings() {
        let home = tempfile::tempdir().unwrap();
        let with = |log_sessions| {
            Adapters::new(Rc::new(Config {
                data_dir: home.path().join("data"),
                runs_dir: home.path().join("runs"),
                log_sessions,
                ..Config::default()
            }))
        };
        Notes::in_folder(&home.path().join("data"))
            .add("Mail", "Be brief")
            .unwrap();
        assert_eq!(with(false).app_notes("mail.app").unwrap().lines, ["Be brief"]);
        let log = home.path().join("runs/s_1.jsonl");
        for (on, lines) in [(false, 0), (true, 1)] {
            with(on).journal("s_1").note("turn", json!({}));
            let written = std::fs::read_to_string(&log).unwrap_or_default();
            assert_eq!(written.lines().count(), lines);
        }
    }
}
