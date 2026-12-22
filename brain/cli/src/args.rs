//! The command line.

use crate::given::{Given, Settings};

pub const HELP: &str = "\
The brain of Freefall, the voice and screen agent for your computer.

usage: freefall <command> [options]

  serve           a brain for a front end of your own, at ws://127.0.0.1:PORT/v1/session
    --port PORT                 8765 unless you say another
  speech-model    speech-to-text on this computer: status, install MODEL or remove MODEL
  notes           what the model should know in one app only: list, add APP TEXT, remove APP or clear
  models          the public models of --vendor openrouter or vercel
    --vision --tools            only those that take images, only those that call tools
    --refresh                   ask again instead of using the copy of the last day
  doctor          what works on this computer and what to fix
    --ping                      ask the model for a word
  mcp             tools for other agents, over stdio

Settings come from ~/.config/freefall/config.toml, ./freefall.toml, FREEFALL_* and these options:
  --config FILE  --provider SPEC  --decider SPEC  --stt SPEC  --stt-language CODE  --runs-dir FOLDER
A SPEC is vendor:model, such as claude-code:claude-opus-5-6. Whoever names no
provider gets the first that works: a key, the plan of a CLI signed in here, Ollama.";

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

#[derive(Debug, PartialEq)]
pub struct Serve {
    pub settings: Settings,
    pub port: u16,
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
    pub refresh: bool,
}

#[derive(Debug, PartialEq)]
pub struct Doctor {
    pub settings: Settings,
    pub ping: bool,
}

/// The error is a sentence for whoever typed it.
pub fn parse(args: &[String]) -> Result<Command, String> {
    let Some((command, rest)) = args.split_first() else {
        return Ok(Command::Help);
    };
    Ok(match command.as_str() {
        "help" | "-h" | "--help" => Command::Help,
        "--version" => Command::Version,
        "serve" => {
            let mut given = Given::read(rest, &["port"], &[])?;
            Command::Serve(Serve {
                port: match given.option("port") {
                    Some(port) => port.parse().map_err(|_| format!("port must be 0-65535, got {port}"))?,
                    None => 8765,
                },
                settings: given.settings(),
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
            let given = Given::read(rest, &[], &[])?;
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
                change,
                settings: given.settings(),
            })
        }
        "models" => {
            let mut given = Given::read(rest, &["vendor"], &["vision", "tools", "refresh"])?;
            let vendor = given
                .option("vendor")
                .ok_or("models needs --vendor openrouter or --vendor vercel")?;
            Command::Models(Models {
                vendor,
                vision: given.flag("vision"),
                tools: given.flag("tools"),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Command, String> {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse(&args)
    }

    #[test]
    fn a_brain_may_get_settings_of_its_own() {
        let line = "serve --port 8767 --provider claude-code:m --stt-language=es --runs-dir runs --config my.toml";
        let options = "provider = 'claude-code:m'\nstt_language = 'es'\nruns_dir = 'runs'\nlog_sessions = true";
        let settings = Settings {
            file: Some("my.toml".into()),
            options: options.parse().unwrap(),
        };
        assert_eq!(parsed(line), Ok(Command::Serve(Serve { settings, port: 8767 })));
        let settings = Settings::default();
        assert_eq!(parsed("serve"), Ok(Command::Serve(Serve { settings, port: 8765 })));
    }

    #[test]
    fn a_note_may_look_like_an_option() {
        let args = ["notes", "add", "--", "Mail", "--sign with Sam"].map(str::to_owned);
        let Ok(Command::Notes(notes)) = parse(&args) else {
            panic!("not notes")
        };
        let (app, text) = ("Mail".into(), "--sign with Sam".into());
        assert_eq!(notes.change, Change::Add { app, text });
    }

    #[test]
    fn what_a_command_does_not_take_is_named() {
        for (line, why) in [
            ("run", "there is no command \"run\": see freefall --help"),
            ("serve --pointer x", "there is no option --pointer: see freefall --help"),
            // Nor a short form of one.
            (
                "models --vendor vercel --vis",
                "there is no option --vis: see freefall --help",
            ),
            (
                "models --vendor vercel --vision=no",
                "there is no option --vision=no: see freefall --help",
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
        for line in ["", "help", "--help"] {
            assert_eq!(parsed(line), Ok(Command::Help));
        }
        assert_eq!(
            parsed("speech-model install"),
            Ok(Command::SpeechModel(SpeechModel::Install(None)))
        );
    }
}
