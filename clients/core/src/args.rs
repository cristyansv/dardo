//! What the user typed after the name of the program.

use std::ops::RangeInclusive;

use freefall::{Given, Settings};
use freefall_protocol::Mode;

pub const HELP: &str = r#"Freefall does what you ask for on this computer.

usage: freefall [--text "what to do"] [options]

  --text TEXT       do this and end; without it Freefall asks you, time after time
  --mode MODE       dry-run     say what it would do, and do nothing (as it starts)
                    background  do it in one app, without your mouse: needs --private
                    guide       explain it to you, and do nothing
  --private APP     share the windows of this app and nothing else
  --provider MODEL  who thinks, such as claude-code or openai:gpt-6-luna; without
                    it the first that works here
  --decider MODEL   who judges what is risky; without it this computer does
  --seconds N       the longest a task may take (120)
  --max-width N     the longest side of a picture, in pixels (1920)
  --yes             agree to who gets to see the screen
  --fake            try it on a screen that is none
  --config FILE     other settings than those in ~/.config/freefall/config.toml
  --runs-dir FOLDER keep a record of each session there

freefall help tells about its other commands: doctor, models, notes, serve, mcp.
"#;

const WIDTHS: RangeInclusive<usize> = 320..=7680;
const WIDTH: usize = 1920;

#[derive(Debug, PartialEq)]
pub struct Args {
    pub text: Option<String>,
    pub mode: Mode,
    /// The app to share, by name.
    pub private: Option<String>,
    pub fake: bool,
    /// The user agrees to who sees the screen.
    pub yes: bool,
    /// The longest side of a picture.
    pub max_width: usize,
    pub settings: Settings,
}

impl Args {
    /// The error is a sentence for whoever typed them.
    pub fn read(args: &[String]) -> Result<Args, String> {
        let options = ["text", "mode", "private", "seconds", "max-width"];
        let mut given = Given::read(args, &options, &["fake", "yes"])?;
        if let Some(word) = given.words().first() {
            return Err(format!("what is {word:?}? Write --text \"what to do\""));
        }
        let mode = match given.option("mode") {
            Some(name) => Mode::parse(&name).ok_or("--mode is dry-run, background or guide")?,
            None => Mode::default(),
        };
        let text = given.option("text");
        let private = given.option("private");
        let max_width = match given.option("max-width") {
            Some(width) => width_of(&width)?,
            None => WIDTH,
        };
        let seconds = given.option("seconds").map(|n| seconds_of(&n)).transpose()?;
        let args = Args {
            text,
            mode,
            private,
            fake: given.flag("fake"),
            yes: given.flag("yes"),
            max_width,
            settings: match seconds {
                Some(seconds) => given.settings().with("max_seconds", seconds),
                None => given.settings(),
            },
        };
        args.check()?;
        Ok(args)
    }

    fn check(&self) -> Result<(), String> {
        if self.text.as_ref().is_some_and(|text| text.trim().is_empty()) {
            return Err("--text needs something to do".into());
        }
        match self.mode {
            // TODO(drive): the hands for it are written and tested without a
            // screen, but nobody has seen them on one, and the user has no
            // way to answer a question of the agent here.
            Mode::Drive => Err("Drive mode, with your mouse and keyboard, is not offered here yet".into()),
            Mode::Background if self.private.is_none() => {
                Err("Background mode acts in one app: add --private APP, such as --private notepad".into())
            }
            _ => Ok(()),
        }
    }
}

fn width_of(given: &str) -> Result<usize, String> {
    let width = given.parse().ok().filter(|width| WIDTHS.contains(width));
    width.ok_or_else(|| format!("--max-width is {} to {} pixels", WIDTHS.start(), WIDTHS.end()))
}

fn seconds_of(given: &str) -> Result<i64, String> {
    let seconds = given.parse().ok().filter(|seconds| *seconds > 0);
    seconds.ok_or_else(|| "--seconds is a number of seconds".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Args, String> {
        let args: Vec<String> = line.split_whitespace().map(String::from).collect();
        Args::read(&args)
    }

    #[test]
    fn without_any_it_asks_and_does_nothing_yet() {
        let args = read("").unwrap();
        assert_eq!((args.mode, args.text, args.private), (Mode::DryRun, None, None));
        assert_eq!((args.fake, args.yes, args.max_width), (false, false, 1920));
        assert_eq!(args.settings, Settings::default());
    }

    #[test]
    fn everything_can_be_said() {
        let args = read("--mode background --private notepad --text go --fake --yes --max-width 1280").unwrap();
        assert_eq!((args.mode, args.max_width), (Mode::Background, 1280));
        assert_eq!(
            (args.text.as_deref(), args.private.as_deref()),
            (Some("go"), Some("notepad"))
        );
        assert!(args.fake && args.yes);
        let args = read("--provider claude-code --seconds 30 --mode guide").unwrap();
        let settings = Settings::default()
            .with("provider", "claude-code")
            .with("max_seconds", 30);
        assert_eq!((args.mode, args.settings), (Mode::Guide, settings));
    }

    #[test]
    fn what_cannot_be_done_is_refused_in_words() {
        for (line, why) in [
            ("--mode drive", "not offered here yet"),
            ("--mode background", "add --private APP"),
            ("--mode fast", "--mode is dry-run"),
            ("--max-width 100", "320 to 7680"),
            ("--max-width wide", "320 to 7680"),
            ("--seconds 0", "--seconds is"),
            ("--seconds soon", "--seconds is"),
            ("--text", "--text needs a value"),
            ("--text=", "--text needs something to do"),
            ("open notes", "what is \"open\"?"),
            ("--brain ws://1.2.3.4/v1", "there is no option --brain"),
        ] {
            let refused = read(line).unwrap_err();
            assert!(refused.contains(why), "{line}: {refused}");
        }
    }
}
