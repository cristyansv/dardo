//! The adapters that the settings name.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use freefall_data::{Notes, RunLog};
use freefall_http::Http;
use freefall_kernel::config::ConfigError;
use freefall_kernel::{Config, Conversation, Model, Recognizer, split_spec};
use freefall_planner::{AppNotes, Journal};
use freefall_server::{Call, Judge, LiveParts, Services};
use freefall_speech::push_to_talk;
use futures_util::future::LocalBoxFuture;

use crate::live;

pub struct Adapters {
    config: Rc<Config>,
    http: Http,
    speech: Rc<dyn Recognizer>,
    /// The next task finds the process that Claude Code started ahead: one
    /// for each job, because it starts with the instructions of that job.
    claude_code: RefCell<HashMap<String, Rc<dyn Model>>>,
}

impl Adapters {
    pub fn new(config: Rc<Config>) -> Adapters {
        let http = Http::new();
        Adapters {
            speech: push_to_talk(&config, &http),
            config,
            http,
            claude_code: RefCell::default(),
        }
    }

    fn model_for(&self, job: &str, spec: &str) -> Result<Rc<dyn Model>, ConfigError> {
        let make = || freefall_models::make(spec, &self.config, &self.http);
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
        live::conversation(spec, system, &self.config)
    }

    fn decider(&self, spec: &str) -> Judge {
        let config = &self.config;
        let model = |model: &str| self.model_for(spec, model);
        let judge = freefall_decide::make(spec, config, &self.http, model).map_err(|e| e.to_string())?;
        let has_key = config.missing_key(spec).is_none();
        let is_offline = matches!(&split_spec(spec).0[..], "local" | "heuristic" | "none");
        Ok(Some(judge).filter(|_| has_key && !is_offline))
    }

    fn speech(&self) -> Rc<dyn Recognizer> {
        self.speech.clone()
    }

    fn live<'a>(&'a self, spec: &'a str, parts: LiveParts) -> LocalBoxFuture<'a, Result<Box<dyn Call>, String>> {
        Box::pin(live::call(spec, parts, &self.config, &self.http))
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
}

#[cfg(test)]
mod tests {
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
