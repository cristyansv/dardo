//! The command line.

use crate::given::{Given, Settings};

pub const HELP: &str = "\
The brain of Freefall, the voice and screen agent for your computer.

usage: freefall <command> [options]

  serve           a brain for a front end of your own, at ws://127.0.0.1:PORT/v1/session
    --port PORT                 8765 unless you say another
  speech-model    speech-to-text on this computer: list, install MODEL or remove MODEL
  notes           what the model should know in one app only: list, add APP TEXT, remove APP or clear
  models          the public models of --vendor openrouter or vercel
    --vision --tools            only those that take images, only those that call tools
    --refresh                   ask again instead of using the copy of the last day
  tried           what you asked for lately, where it looks as if that had not worked
    --since TIME                only of that time until now, as in 2h, 30m or 7d
    --json                      for a program: a line for each
  doctor          what works on this computer and what to fix
    --ping                      ask the model for a word
  mcp             tools for other agents, over stdio

Settings come from ~/.config/freefall/config.toml, ./freefall.toml, FREEFALL_* and these options:
  --config FILE  --provider SPEC  --decider SPEC  --stt SPEC  --stt-language CODE  --runs-dir FOLDER
A SPEC is vendor:model, such as claude-code:claude-sonnet-5-6, which thinks for
whoever names no provider. A key counts only for a service that you name.";

#[derive(Debug, PartialEq)]
pub enum Command {
    Help,
    Version,
    Serve(Serve),
    SpeechModel(SpeechModel),
    Notes(Notes),
    Models(Models),
    Tried(Tried),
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
    List,
    /// `None`: the one Freefall suggests.
    Install(Option<String>),
    Remove(String),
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
pub struct Tried {
    pub settings: Settings,
    /// In milliseconds.
    pub since: Option<i64>,
    pub json: bool,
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
            [] | ["list"] => SpeechModel::List,
            ["install"] => SpeechModel::Install(None),
            ["install", model] => SpeechModel::Install(Some(model.to_string())),
            ["remove", model] => SpeechModel::Remove(model.to_string()),
            _ => return Err("speech-model takes list, install MODEL or remove MODEL".into()),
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
        "tried" => {
            let mut given = Given::read(rest, &["since"], &["json"])?;
            Command::Tried(Tried {
                since: given.option("since").map(|time| milliseconds(&time)).transpose()?,
                json: given.flag("json"),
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

/// `2h`, `30m`, `7d`.
fn milliseconds(time: &str) -> Result<i64, String> {
    let of = |unit: char, minutes: i64| {
        let count: u32 = time.strip_suffix(unit)?.parse().ok()?;
        Some(i64::from(count) * minutes * 60_000)
    };
    let read = of('m', 1).or_else(|| of('h', 60)).or_else(|| of('d', 24 * 60));
    read.ok_or_else(|| format!("since takes a time as in 2h, 30m or 7d, got {time}"))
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
    fn a_time_is_so_many_minutes_hours_or_days() {
        for (time, minutes) in [("30m", 30), ("2h", 120), ("7d", 7 * 24 * 60)] {
            let Ok(Command::Tried(tried)) = parsed(&format!("tried --since {time} --json")) else {
                panic!("{time}")
            };
            assert_eq!((tried.since, tried.json), (Some(minutes * 60_000), true));
        }
        for time in ["2", "h", "-2h", "2 h", "two", "1.5h"] {
            let args = ["tried".into(), format!("--since={time}")];
            let why = format!("since takes a time as in 2h, 30m or 7d, got {time}");
            assert_eq!(parse(&args), Err(why));
        }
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
                "speech-model remove",
                "speech-model takes list, install MODEL or remove MODEL",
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
