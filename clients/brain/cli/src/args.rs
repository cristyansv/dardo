//! The command line.

use std::collections::{BTreeMap, BTreeSet};
use std::env::current_dir;

use freefall_kernel::Config;
use freefall_kernel::config::{ConfigError, Env, Sources};
use toml::{Table, Value};

pub const HELP: &str = "\
The brain of Freefall, the voice and screen agent for your computer.

usage: freefall <command> [options]

  serve           listen for the app
    --host HOST --port PORT     where (127.0.0.1:8765)
    --app-provider SPEC         the app's model, unless the settings name one of the same service
    --only-named-hosted         use a hosted safety checker or speech-to-text only when you named it
  speech-model    speech-to-text on this computer: status, install MODEL or remove MODEL
  notes           what the model should know in one app only: list, add APP TEXT, remove APP or clear
    --json                      one JSON object
  models          the public models of --vendor openrouter or vercel
    --vision --tools            only those that take images, only those that call tools
    --json --refresh            one JSON object; ask again instead of using the copy of the last day
  doctor          what works on this computer and what to fix
    --ping                      ask the model for a word
  mcp             tools for other agents, over stdio

Settings come from ~/.config/freefall/config.toml, ./freefall.toml, FREEFALL_* and these options:
  --config FILE  --provider SPEC  --decider SPEC  --stt SPEC  --stt-language CODE  --runs-dir FOLDER
A SPEC is vendor:model, such as claude-code:claude-opus-5-6.";

/// Options that every command with settings takes.
const SETTINGS: [&str; 5] = ["provider", "decider", "stt", "stt-language", "runs-dir"];

#[derive(Debug, PartialEq)]
pub enum Command {
    Help,
    Version,
    Serve(Serve),
    SpeechModel(SpeechModel),
    Notes(Notes),
    Models(Models),
    Doctor(Doctor),
    Mcp,
}

/// Where the settings of a command come from, besides the usual files and
/// the environment.
#[derive(Debug, Default, PartialEq)]
pub struct Settings {
    file: Option<String>,
    options: Table,
    app_provider: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct Serve {
    pub settings: Settings,
    pub host: String,
    pub port: u16,
    pub only_named_hosted: bool,
}

#[derive(Debug, PartialEq)]
pub enum SpeechModel {
    Status,
    /// `None`: the one Freefall suggests.
    Install(Option<String>),
    Remove(Option<String>),
}

#[derive(Debug, PartialEq)]
pub struct Notes {
    pub settings: Settings,
    pub json: bool,
    pub change: Change,
}

/// To the notes about apps.
#[derive(Debug, PartialEq)]
pub enum Change {
    None,
    Add { app: String, text: String },
    Remove { app: String },
    Clear,
}

#[derive(Debug, PartialEq)]
pub struct Models {
    pub settings: Settings,
    pub vendor: String,
    pub vision: bool,
    pub tools: bool,
    pub json: bool,
    pub refresh: bool,
}

#[derive(Debug, PartialEq)]
pub struct Doctor {
    pub settings: Settings,
    pub ping: bool,
}

impl Settings {
    pub fn load(self, env: Env) -> Result<Config, ConfigError> {
        Config::load(Sources {
            env,
            file: self.file.map(Into::into),
            working_directory: current_dir().ok(),
            overrides: self.options,
            app_provider: self.app_provider,
        })
    }
}

/// The error is a sentence for whoever typed it.
pub fn parse(args: &[String]) -> Result<Command, String> {
    let Some((command, rest)) = args.split_first() else {
        return Ok(Command::Help);
    };
    Ok(match command.as_str() {
        "-h" | "--help" => Command::Help,
        "--version" => Command::Version,
        // Apps from before this program start the brain as a Python module.
        "-I" | "-B" => return parse(rest),
        "-m" => return parse(rest.get(1..).unwrap_or_default()),
        "serve" => {
            let mut given = Given::read(rest, &["host", "port", "app-provider"], &["only-named-hosted"])?;
            Command::Serve(Serve {
                host: given.option("host").unwrap_or_else(|| "127.0.0.1".into()),
                port: match given.option("port") {
                    Some(port) => port.parse().map_err(|_| format!("port must be 0-65535, got {port}"))?,
                    None => 8765,
                },
                only_named_hosted: given.flag("only-named-hosted"),
                settings: Settings {
                    app_provider: given.option("app-provider"),
                    ..given.settings()
                },
            })
        }
        "speech-model" => Command::SpeechModel(match &Given::read(rest, &[], &[])?.words()[..] {
            ["status"] => SpeechModel::Status,
            ["install"] => SpeechModel::Install(None),
            ["install", model] => SpeechModel::Install(Some(model.to_string())),
            ["remove"] => SpeechModel::Remove(None),
            ["remove", model] => SpeechModel::Remove(Some(model.to_string())),
            _ => return Err("speech-model takes status, install MODEL or remove MODEL".into()),
        }),
        "notes" => {
            let mut given = Given::read(rest, &[], &["json"])?;
            let change = match given.words()[..] {
                [] | ["list"] => Change::None,
                ["add", app, text] => Change::Add {
                    app: app.into(),
                    text: text.into(),
                },
                ["remove", app] => Change::Remove { app: app.into() },
                ["clear"] => Change::Clear,
                _ => return Err("notes takes list, add APP TEXT, remove APP or clear".into()),
            };
            Command::Notes(Notes {
                json: given.flag("json"),
                change,
                settings: given.settings(),
            })
        }
        "models" => {
            let mut given = Given::read(rest, &["vendor"], &["vision", "tools", "json", "refresh"])?;
            let vendor = given
                .option("vendor")
                .ok_or("models needs --vendor openrouter or --vendor vercel")?;
            Command::Models(Models {
                vendor,
                vision: given.flag("vision"),
                tools: given.flag("tools"),
                json: given.flag("json"),
                refresh: given.flag("refresh"),
                settings: given.settings(),
            })
        }
        "doctor" => {
            let mut given = Given::read(rest, &[], &["ping"])?;
            Command::Doctor(Doctor {
                ping: given.flag("ping"),
                settings: given.settings(),
            })
        }
        "mcp" => Command::Mcp,
        other => return Err(format!("there is no command {other:?}: see freefall --help")),
    })
}

/// The arguments of a command, read by what it takes.
#[derive(Debug, Default)]
struct Given {
    options: BTreeMap<String, String>,
    flags: BTreeSet<String>,
    words: Vec<String>,
}

impl Given {
    /// Names count only when they are written in full: a short form could
    /// turn on what a rule about the long one forbids.
    fn read(args: &[String], options: &[&str], flags: &[&str]) -> Result<Given, String> {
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

    fn option(&mut self, name: &str) -> Option<String> {
        self.options.remove(name)
    }

    fn flag(&mut self, name: &str) -> bool {
        self.flags.remove(name)
    }

    fn words(&self) -> Vec<&str> {
        self.words.iter().map(String::as_str).collect()
    }

    fn settings(mut self) -> Settings {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Command, String> {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse(&args)
    }

    #[test]
    fn the_app_starts_a_brain() {
        let line = "-I -B -m freefall.cli serve --host 127.0.0.1 --port 8767 --app-provider claude-code:m --stt \
                    cohere:transcribe-2-nano --stt-language=es --only-named-hosted";
        let Ok(Command::Serve(serve)) = parsed(line) else {
            panic!("not a brain")
        };
        assert_eq!(
            (&serve.host[..], serve.port, serve.only_named_hosted),
            ("127.0.0.1", 8767, true)
        );
        assert_eq!(serve.settings.app_provider.as_deref(), Some("claude-code:m"));
        let options = "stt = 'cohere:transcribe-2-nano'\nstt_language = 'es'".parse().unwrap();
        assert_eq!(serve.settings.options, options);
        let Ok(Command::Serve(serve)) = parsed("serve --runs-dir runs --config my.toml") else {
            panic!("not a brain")
        };
        assert_eq!((&serve.host[..], serve.port), ("127.0.0.1", 8765));
        assert_eq!(serve.settings.file.as_deref(), Some("my.toml"));
        assert_eq!(serve.settings.options["log_sessions"], Value::Boolean(true));
    }

    #[test]
    fn a_note_may_look_like_an_option() {
        let args = ["notes", "--json", "add", "--", "Mail", "--sign with Sam"].map(str::to_owned);
        let Ok(Command::Notes(notes)) = parse(&args) else {
            panic!("not notes")
        };
        assert!(notes.json);
        let (app, text) = ("Mail".into(), "--sign with Sam".into());
        assert_eq!(notes.change, Change::Add { app, text });
    }

    #[test]
    fn what_a_command_does_not_take_is_named() {
        for (line, why) in [
            ("run", "there is no command \"run\": see freefall --help"),
            ("serve --pointer x", "there is no option --pointer: see freefall --help"),
            // Nor a short form of one.
            ("serve --only", "there is no option --only: see freefall --help"),
            (
                "serve --only-named-hosted=no",
                "there is no option --only-named-hosted=no: see freefall --help",
            ),
            ("serve --port", "--port needs a value"),
            ("serve --port 70000", "port must be 0-65535, got 70000"),
            (
                "speech-model erase",
                "speech-model takes status, install MODEL or remove MODEL",
            ),
            ("notes add Mail", "notes takes list, add APP TEXT, remove APP or clear"),
            ("models", "models needs --vendor openrouter or --vendor vercel"),
        ] {
            assert_eq!(parsed(line), Err(why.into()));
        }
        assert_eq!(parsed(""), Ok(Command::Help));
        assert_eq!(
            parsed("speech-model install"),
            Ok(Command::SpeechModel(SpeechModel::Install(None)))
        );
    }
}
