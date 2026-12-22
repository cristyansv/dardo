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
    /// Names count only when they are written in full: a short form could
    /// turn on what a rule about the long one forbids. The error is a sentence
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
            app_provider: None,
        }
    }
}

/// Where settings come from, besides the usual files and the environment.
#[derive(Debug, Default, PartialEq)]
pub struct Settings {
    pub(crate) file: Option<String>,
    pub(crate) options: Table,
    pub(crate) app_provider: Option<String>,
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
            app_provider: self.app_provider,
        })
    }

    /// What a brain can start with, and what it does otherwise than the user
    /// may expect. `only_named`: no company checks a line or hears the user
    /// because of a key alone.
    pub fn settle(self, env: Env, only_named: bool) -> Result<(Config, Vec<String>), ConfigError> {
        let mut config = self.load(env)?;
        look_for_a_model(&mut config).map_err(|why| ConfigError::new(why.to_string()))?;
        if only_named {
            let why = "this brain sends data only to hosted services you named";
            let kept = keep_unnamed_local(&mut config, why, "Settings > Voice, or --stt");
            config.kept_local.extend(kept);
        }
        let missing = leave_out(&mut config);
        let kept = config.kept_local.iter().chain(&config.provider_note);
        let notes = kept.chain(&missing).cloned().collect();
        Ok((config, notes))
    }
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

/// For a user who named none: the first that works on this computer.
pub(crate) async fn name_a_model(config: &mut Config, http: &Http, plans: impl Future<Output = Plans>) {
    if config.named.contains("provider") {
        return;
    }
    if let Some(spec) = first_model::pick(config, http, plans).await {
        config.provider_note = Some(format!(
            "you named no model, so this uses {spec}, which works here (another one: --provider)"
        ));
        config.provider = spec;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(line: &str, vars: &[(&str, &str)], only_named: bool) -> (Config, Vec<String>) {
        let home = tempfile::tempdir().unwrap();
        let home = ("HOME", home.path().to_str().unwrap());
        let vars = vars.iter().chain([&home]).map(|(k, v)| (k.to_string(), v.to_string()));
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        let settings = Given::read(&args, &[], &[]).unwrap().settings();
        settings.settle(vars.collect(), only_named).unwrap()
    }

    #[test]
    fn a_key_alone_picks_no_company_where_only_the_named_ones_count() {
        let key = [("OPENAI_API_KEY", "k")];
        let (config, notes) = settle("--provider anthropic:m", &key, true);
        assert_eq!((&config.decider[..], &config.stt[..]), ("local", "off"));
        let why = "this brain sends data only to hosted services you named";
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(notes.iter().all(|note| note.starts_with(why)), "{notes:?}");
        let (config, notes) = settle("--provider anthropic:m", &key, false);
        assert!(config.decider.starts_with("openai:"), "{}", config.decider);
        assert_eq!(notes, [""; 0]);
        let (config, notes) = settle("--provider anthropic:m --decider openai:x --stt off", &key, true);
        assert_eq!((&config.decider[..], &notes[..]), ("openai:x", &[][..]));
    }

    #[test]
    fn who_names_no_model_gets_the_first_that_works() {
        let key = [("ANTHROPIC_API_KEY", "k"), ("OPENAI_API_KEY", "k")];
        let (config, notes) = settle("--decider local --stt off", &key, true);
        assert_eq!(config.provider, "openai:gpt-6-luna");
        let note = "you named no model, so this uses openai:gpt-6-luna, which works here (another one: --provider)";
        assert_eq!(notes[..1], [note]);
        let (config, notes) = settle("--provider anthropic:m --decider local --stt off", &key, true);
        assert_eq!((&config.provider[..], notes), ("anthropic:m", vec![]));
    }

    #[test]
    fn what_a_program_sets_counts_as_typed() {
        let settings = Settings::default().with("stt", "off").with("max_seconds", 9);
        let env = [("OPENAI_API_KEY".into(), "k".into())].into_iter().collect();
        let config = settings.load(env).unwrap();
        assert_eq!((&config.stt[..], config.max_seconds), ("off", 9.0));
    }
}
