//! What was typed after the name of a program, and the settings in it.

use std::collections::{BTreeMap, BTreeSet};
use std::env::current_dir;
use std::io;

use freefall_http::Http;
use freefall_kernel::Config;
use freefall_kernel::config::{ConfigError, Env, Sources};
use freefall_kernel::egress::keep_unnamed_local;
use freefall_kernel::keyless::leave_out;
use freefall_models::accounts;
use freefall_models::first_model::{self, Plans};
use tokio::runtime::{Builder, LocalOptions};
use toml::{Table, Value};

use crate::live::longer_silence;

/// The options that are settings. Each is taken wherever settings are.
const SETTINGS: [&str; 5] = ["provider", "decider", "stt", "stt-language", "runs-dir"];

/// Arguments, read by what the program takes.
#[derive(Debug, Default)]
pub struct Given {
    options: BTreeMap<String, String>,
    flags: BTreeSet<String>,
    words: Vec<String>,
}

impl Given {
    /// Names count only when they are written in full. The error is a sentence
    /// for whoever typed them.
    pub fn read(args: &[String], options: &[&str], flags: &[&str]) -> Result<Given, String> {
        let mut given = Given::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let Some(name) = arg.strip_prefix("--") else {
                given.words.push(arg.clone());
                continue;
            };
            if name.is_empty() {
                // What follows are words, whatever they begin with.
                given.words.extend(args.by_ref().cloned());
                break;
            }
            let (name, value) = match name.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (name, None),
            };
            if options.contains(&name) || SETTINGS.contains(&name) || name == "config" {
                let value = value.or_else(|| args.next().cloned());
                let value = value.ok_or_else(|| format!("--{name} needs a value"))?;
                given.options.insert(name.into(), value);
            } else if flags.contains(&name) && value.is_none() {
                given.flags.insert(name.into());
            } else {
                return Err(format!("there is no option {arg}: see freefall --help"));
            }
        }
        Ok(given)
    }

    pub fn option(&mut self, name: &str) -> Option<String> {
        self.options.remove(name)
    }

    pub fn flag(&mut self, name: &str) -> bool {
        self.flags.remove(name)
    }

    pub fn words(&self) -> Vec<&str> {
        self.words.iter().map(String::as_str).collect()
    }

    pub fn settings(mut self) -> Settings {
        let mut options = Table::new();
        for name in SETTINGS {
            if let Some(value) = self.option(name) {
                options.insert(name.replace('-', "_"), value.into());
            }
        }
        if options.contains_key("runs_dir") {
            options.insert("log_sessions".into(), Value::Boolean(true));
        }
        Settings {
            file: self.option("config"),
            options,
        }
    }
}

/// Where settings come from, besides the usual files and the environment.
#[derive(Debug, Default, PartialEq)]
pub struct Settings {
    pub(crate) file: Option<String>,
    pub(crate) options: Table,
}

impl Settings {
    /// As if the user had typed it.
    pub fn with(mut self, name: &str, value: impl Into<Value>) -> Settings {
        self.options.insert(name.into(), value.into());
        self
    }

    pub fn load(self, env: Env) -> Result<Config, ConfigError> {
        Config::load(Sources {
            env,
            file: self.file.map(Into::into),
            working_directory: current_dir().ok(),
            overrides: self.options,
            app_provider: None,
        })
    }

    /// What a brain can start with. Claude Code thinks for whoever names no
    /// model, whatever keys are there. Its notes are for the user.
    pub fn settle(self, env: Env) -> Result<Config, ConfigError> {
        self.load(env).map(settled)
    }

    /// The same for a program that says who gets to see the screen, and asks
    /// before anybody does: there the first model that works will do.
    pub fn settle_on_what_works(self, env: Env) -> Result<Config, ConfigError> {
        let mut config = self.load(env)?;
        look_for_a_model(&mut config).map_err(|why| ConfigError::new(why.to_string()))?;
        Ok(settled(config))
    }
}

fn settled(mut config: Config) -> Config {
    keep_to_the_named(&mut config);
    leave_out(&mut config);
    config.notes.extend(longer_silence(&config));
    config
}

/// Before anything runs, and so on a runtime of its own.
fn look_for_a_model(config: &mut Config) -> io::Result<()> {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build_local(LocalOptions::default())?;
    let asked = config.clone();
    let plans = async { accounts::check(&asked).await.plans() };
    runtime.block_on(name_a_model(config, &Http::new(), plans));
    Ok(())
}

/// No company checks a line or hears the user because of a key alone.
pub(crate) fn keep_to_the_named(config: &mut Config) {
    keep_unnamed_local(config, "this brain sends data only to hosted services you named");
}

/// For a user who named none: the first that works on this computer.
pub(crate) async fn name_a_model(config: &mut Config, http: &Http, plans: impl Future<Output = Plans>) {
    if config.named.contains("provider") {
        return;
    }
    if let Some(spec) = first_model::pick(config, http, plans).await {
        config.notes.push(format!(
            "you named no model, so this uses {spec}, which works here (another one: --provider)"
        ));
        config.provider = spec;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What was typed, on a computer with these variables and nothing else.
    fn typed(line: &str, vars: &[(&str, &str)]) -> (Settings, Env) {
        let nothing = [
            ("HOME", "/nowhere"),
            ("FREEFALL_CLAUDE_BIN", "/nowhere"),
            ("FREEFALL_CODEX_BIN", "/nowhere"),
        ];
        let vars = nothing.iter().chain(vars).map(|(k, v)| (k.to_string(), v.to_string()));
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        (Given::read(&args, &[], &[]).unwrap().settings(), vars.collect())
    }

    fn settle(line: &str, vars: &[(&str, &str)]) -> Config {
        let (settings, env) = typed(line, vars);
        settings.settle(env).unwrap()
    }

    #[test]
    fn a_key_alone_picks_no_company() {
        let key = ("OPENAI_API_KEY", "k");
        let Config {
            decider,
            stt,
            live_provider,
            notes,
            ..
        } = settle("--provider anthropic:m", &[key]);
        assert_eq!([&*decider, &*live_provider], ["local", "off"]);
        assert_eq!(stt, Config::default().stt, "it hears here");
        let why = "this brain sends data only to hosted services you named";
        assert!(notes.len() == 1 && notes[0].starts_with(why), "{notes:?}");
        let live = ("FREEFALL_LIVE_PROVIDER", "openai:y");
        let named = settle("--provider anthropic:m --decider openai:x", &[key, live]);
        assert_eq!([&*named.decider, &*named.live_provider], ["openai:x", "openai:y"]);
        assert!(named.notes.is_empty(), "{:?}", named.notes);
    }

    /// It may be there for another program, and its company would get the screen.
    #[test]
    fn a_key_alone_picks_no_model() {
        let keys = [("ANTHROPIC_API_KEY", "k"), ("OPENAI_API_KEY", "k")];
        let config = settle("--decider local", &keys);
        assert_eq!(config.provider, "claude-code:claude-sonnet-5-6");
        assert_eq!(config.live_provider, config.provider);
        assert!(config.notes.is_empty(), "{:?}", config.notes);
        let named = settle("--provider anthropic:m --decider local", &keys);
        assert_eq!(named.provider, "anthropic:m");
    }

    #[test]
    fn where_the_user_is_asked_the_first_model_that_works_will_do() {
        let first = |line| {
            let (settings, env) = typed(line, &[("OPENAI_API_KEY", "k"), ("FREEFALL_LIVE_PROVIDER", "off")]);
            settings.settle_on_what_works(env).unwrap()
        };
        let config = first("--decider local");
        assert_eq!(config.provider, "openai:gpt-6-luna");
        let note = "you named no model, so this uses openai:gpt-6-luna, which works here (another one: --provider)";
        assert_eq!(config.notes, [note]);
        assert_eq!(first("--provider anthropic:m --decider local").provider, "anthropic:m");
    }

    #[test]
    fn a_silence_that_claude_code_does_not_keep_is_told() {
        let notes = |ms, live| {
            let vars = [
                ("FREEFALL_LIVE_SILENCE_MS", ms),
                ("FREEFALL_LIVE_PROVIDER", live),
                ("OPENAI_API_KEY", "k"),
            ];
            settle("", &vars).notes
        };
        let told = "live_silence_ms is 300, but Live with Claude Code waits for 500 ms: after less it would cut a \
                    sentence in two";
        assert_eq!(notes("300", "claude-code:m"), [told]);
        // Enough, or somebody else listens.
        for (ms, live) in [("500", "claude-code:m"), ("300", "off"), ("300", "openai-realtime:x")] {
            assert!(!notes(ms, live).contains(&told.to_owned()), "{ms} {live}");
        }
        assert!(settle("", &[]).notes.is_empty(), "nobody asked for less");
    }

    #[test]
    fn what_a_program_sets_counts_as_typed() {
        let settings = Settings::default().with("stt", "off").with("max_seconds", 9);
        let env = [("OPENAI_API_KEY".into(), "k".into())].into_iter().collect();
        let config = settings.load(env).unwrap();
        assert_eq!((&config.stt[..], config.max_seconds), ("off", 9.0));
    }
}
