//! Finding the user's Claude Code and starting it locked down.

use std::collections::VecDeque;
use std::io;
use std::process::Stdio;
use std::time::Duration;

use freefall_kernel::ModelError;
use freefall_kernel::config::{CLAUDE, Env};
use tokio::io::BufReader;

use super::{ClaudeProcess, State};
use crate::program::{Program, Programs};

const INSTALL_HINT: &str = "Freefall could not find a trusted Claude Code CLI. Install it yourself (see \
                                       claude.com/claude-code), run `claude` once to sign in, or set \
                                       FREEFALL_CLAUDE_BIN to its absolute path.";

const LOCKED_DOWN: [&str; 14] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--include-partial-messages",
    "--tools",
    "",
    "--strict-mcp-config",
    "--setting-sources",
    "",
    "--disable-slash-commands",
    "--no-session-persistence",
];

/// The model of `claude-code:model`, which may leave it out.
pub(crate) fn or_default(model: &str) -> &str {
    let (_, usual) = CLAUDE.split_once(':').expect("it names a model");
    if model.is_empty() { usual } else { model }
}

/// The CLI as the user installed it.
#[derive(Debug, Clone)]
pub struct ClaudeCode {
    programs: Programs,
    /// `FREEFALL_CLAUDE_BIN`, an absolute path.
    chosen: Option<String>,
}

impl ClaudeCode {
    pub fn new(env: &Env) -> ClaudeCode {
        ClaudeCode {
            programs: Programs::new(env),
            chosen: env.get("FREEFALL_CLAUDE_BIN").map(str::to_owned),
        }
    }

    /// Looked up for every start: the user may install or update it meanwhile.
    pub(crate) fn find(&self) -> Result<Program, ModelError> {
        self.programs
            .find("claude", self.chosen.as_deref())
            .ok_or_else(|| ModelError::other(INSTALL_HINT))
    }

    /// What a user would type the commands of its installer into.
    pub(super) fn shell(&self) -> Option<Program> {
        self.programs.find("bash", Some("/bin/bash"))
    }

    /// It waits for its first message and nothing leaves this computer until
    /// then, so it can be started ahead of the turn that needs it: starting
    /// takes about as long as a short answer. Without an `effort` (`low` to
    /// `max`) the model thinks as much as it does by itself.
    pub(crate) fn start(&self, model: &str, effort: Option<&str>, system: &str) -> Result<ClaudeProcess, ModelError> {
        let mut args = LOCKED_DOWN.to_vec();
        args.extend(["--model", model]);
        args.extend(effort.into_iter().flat_map(|effort| ["--effort", effort]));
        args.extend(["--system-prompt", system]);
        spawn(&self.find()?, &args).map_err(|e| ModelError::other(format!("could not start Claude Code: {e}")))
    }
}

fn spawn(program: &Program, args: &[&str]) -> io::Result<ClaudeProcess> {
    let folder = tempfile::Builder::new().prefix("freefall-claude-").tempdir()?;
    let errors = tempfile::tempfile()?;
    let mut child = program
        .command()
        .args(args)
        .current_dir(folder.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(errors.try_clone()?)
        .spawn()?;
    let (input, output) = child.stdin.take().zip(child.stdout.take()).expect("both are pipes");
    Ok(ClaudeProcess {
        child,
        input,
        unsent: VecDeque::new(),
        output: BufReader::new(output),
        line: vec![],
        errors,
        state: State::Idle,
        turns: 0,
        began_after: Duration::ZERO,
        _folder: folder,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::{Stub, env};
    use std::path::PathBuf;

    #[tokio::test]
    async fn runs_locked_down_without_a_key_in_an_empty_folder() {
        // No tools and no settings: both are followed by an empty argument.
        let locked_down = "-p --input-format stream-json --output-format stream-json --verbose \
                           --include-partial-messages --tools  --strict-mcp-config --setting-sources  \
                           --disable-slash-commands --no-session-persistence --model claude-haiku-5-5";
        for (effort, rest) in [
            (None, "--system-prompt SYS"),
            (Some("low"), "--effort low --system-prompt SYS"),
        ] {
            let stub = Stub::claude("");
            let process = ClaudeCode::new(&stub.env())
                .start("claude-haiku-5-5", effort, "SYS")
                .unwrap();
            let expected = format!("{locked_down} {rest}");
            let args = stub.wait_seen("args", expected.split(' ').count()).await;
            assert_eq!(args.join(" "), expected);
            let vars = stub.seen("env");
            assert!(!vars.iter().any(|v| v.contains("sk-ant") || v.starts_with("FREEFALL")));
            let folder = PathBuf::from(&stub.seen("folder")[0]);
            let name = folder.file_name().unwrap().to_str().unwrap();
            assert!(name.starts_with("freefall-claude-"), "{name}");
            assert_eq!(folder.read_dir().unwrap().count(), 0);
            drop(process);
            stub.wait_gone(0).await;
            assert!(!folder.exists());
        }
    }

    #[test]
    fn a_missing_program_says_how_to_install_it() {
        for chosen in ["claude", "/nonexistent/claude"] {
            let error = ClaudeCode::new(&env(&[("FREEFALL_CLAUDE_BIN", chosen)]))
                .start("m", None, "SYS")
                .unwrap_err();
            assert_eq!(error.to_string(), INSTALL_HINT);
        }
    }
}
