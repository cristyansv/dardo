//! Whose plan can be used here: what `freefall doctor` says about the agent
//! programs the user signed in to.
//!
//! Each program is asked through its own status command. What it prints can
//! hold an email address or part of a key, so only a category is kept.

use std::process::Output;
use std::time::Duration;

use freefall_kernel::Config;
use futures_util::future::join;
use serde_json::Value;

use crate::claude_process::{self, ClaudeCode};
use crate::codex;
use crate::first_model::Plans;
use crate::json::json_in;
use crate::program::Program;

const LIMIT: Duration = Duration::from_secs(5);

pub struct Report {
    /// One line for each program.
    pub programs: [String; 2],
    pub chatgpt: Plan,
    pub claude: Plan,
}

/// A plan of the user's that can run the model, through their own program.
#[derive(Debug, Clone)]
pub struct Plan {
    /// Where the program is and whether they are signed in.
    pub state: String,
    /// What they have to do first. `None`: it works.
    pub fix: Option<String>,
    pub sign_in: SignIn,
}

impl Report {
    pub fn plans(&self) -> Plans {
        Plans {
            chatgpt: self.chatgpt.fix.is_none(),
            claude: self.claude.fix.is_none(),
        }
    }
}

/// Asks both at once.
pub async fn check(config: &Config) -> Report {
    let codex = codex::find(&config.env, &config.codex_bin).ok_or(codex::MISSING.to_owned());
    let claude = ClaudeCode::new(&config.env).find().map_err(|e| e.to_string());
    let (with_codex, with_claude) = join(
        status(codex.as_ref().ok(), &["login", "status"], of_codex),
        status(claude.as_ref().ok(), &["auth", "status"], of_claude),
    )
    .await;
    Report {
        programs: [
            line("ChatGPT (codex)", with_codex, "provider chatgpt: (no API key)"),
            line(
                "Claude (claude)",
                with_claude,
                "provider claude-code: (runs your own Claude Code CLI, no API key)",
            ),
        ],
        chatgpt: plan("Codex CLI", codex, with_codex, codex::SIGN_IN_HINT),
        claude: plan("Claude Code", claude, with_claude, claude_process::SIGN_IN_HINT),
    }
}

/// Whether somebody is signed in to a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignIn {
    Yes,
    WithApiKey,
    No,
    Unknown,
    NoAnswer,
    NotInstalled,
}

/// `read` tells it from the output of a command that succeeded. Both fail when
/// nobody is signed in.
async fn status(program: Option<&Program>, args: &[&str], read: fn(&str) -> SignIn) -> SignIn {
    let Some(program) = program else {
        return SignIn::NotInstalled;
    };
    match program.run(args, LIMIT).await {
        Some(output) if output.status.success() => read(&text_of(&output)),
        Some(_) => SignIn::No,
        None => SignIn::NoAnswer,
    }
}

fn text_of(output: &Output) -> String {
    [&output.stdout, &output.stderr]
        .map(|bytes| String::from_utf8_lossy(bytes))
        .join("\n")
}

fn of_codex(text: &str) -> SignIn {
    let text = text.to_lowercase();
    if text.contains("not logged in") {
        SignIn::No
    } else if text.contains("chatgpt") {
        SignIn::Yes
    } else if text.contains("api key") {
        SignIn::WithApiKey
    } else {
        SignIn::Unknown
    }
}

fn of_claude(text: &str) -> SignIn {
    match json_in(text) {
        Some((_, status)) if status["loggedIn"] == Value::Bool(true) => SignIn::Yes,
        Some((_, status)) if status["loggedIn"] == Value::Bool(false) => SignIn::No,
        _ => SignIn::Unknown,
    }
}

impl SignIn {
    fn words(self) -> &'static str {
        match self {
            SignIn::Yes => "signed in",
            SignIn::WithApiKey => "signed in with an API key (not a ChatGPT plan)",
            SignIn::No => "not signed in",
            SignIn::Unknown | SignIn::NoAnswer => "sign-in state unknown",
            SignIn::NotInstalled => "not found",
        }
    }
}

/// `route`: what the account is good for here.
fn line(account: &str, state: SignIn, route: &str) -> String {
    match state {
        SignIn::Yes => format!("{account}: signed in; use {route}"),
        SignIn::NoAnswer => format!("{account}: no answer within {} s", LIMIT.as_secs()),
        _ => format!("{account}: {}", state.words()),
    }
}

/// `program`: it, or how to get it. Whoever gives no clear answer may be signed
/// in: a busy computer is late with it, and nothing may wait for that. If they
/// are not, the first request says so.
fn plan(name: &str, program: Result<Program, String>, state: SignIn, sign_in: &str) -> Plan {
    let words = state.words();
    match program {
        Ok(program) => Plan {
            state: format!("{name} at {}, {words}", program.path().display()),
            fix: match state {
                SignIn::No => Some(format!("{name}: {words}. {sign_in}")),
                _ => None,
            },
            sign_in: state,
        },
        Err(how_to_get_it) => Plan {
            state: format!("{name} {words}"),
            fix: Some(how_to_get_it),
            sign_in: state,
        },
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::{env, script};
    use tempfile::TempDir;

    /// A home with these programs in it, chosen so that a real one is never
    /// found.
    fn home(programs: &[(&str, &str)]) -> (TempDir, Config) {
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join(".local/bin");
        for (name, body) in programs {
            script(&bin, name, body);
        }
        let path = |name| bin.join(name).to_str().unwrap().to_owned();
        let env = env(&[
            ("HOME", home.path().to_str().unwrap()),
            ("PATH", ""),
            ("FREEFALL_CODEX_BIN", &path("codex")),
            ("FREEFALL_CLAUDE_BIN", &path("claude")),
            ("ANTHROPIC_API_KEY", "sk-ant-test-not-real"),
        ]);
        (
            home,
            Config {
                env,
                ..Config::default()
            },
        )
    }

    #[tokio::test]
    async fn tells_who_is_signed_in_and_what_it_is_good_for() {
        let (home, config) = home(&[
            (
                "codex",
                r#"[ "$*" = "login status" ] && echo "Logged in using ChatGPT" >&2"#,
            ),
            (
                "claude",
                r#"[ "$*$ANTHROPIC_API_KEY" = "auth status" ] || exit 9
                   echo 'a note'; echo '{"loggedIn": true, "subscriptionType": "max", "email": "a@example.com"}'"#,
            ),
        ]);
        let report = check(&config).await;
        let expected = [
            "ChatGPT (codex): signed in; use provider chatgpt: (no API key)",
            "Claude (claude): signed in; use provider claude-code: (runs your own Claude Code CLI, no API key)",
        ];
        assert_eq!(report.programs, expected);
        let bin = home.path().join(".local/bin");
        let codex = format!("Codex CLI at {}, signed in", bin.join("codex").display());
        assert_eq!((report.chatgpt.state, report.chatgpt.fix), (codex, None));
        let claude = format!("Claude Code at {}, signed in", bin.join("claude").display());
        assert_eq!((report.claude.state, report.claude.fix), (claude, None));
    }

    #[tokio::test]
    async fn a_plan_that_cannot_work_says_what_to_do() {
        for (codex, words, fix) in [
            (
                Some("echo 'Logged in using ChatGPT'; exit 1"),
                ", not signed in",
                "Codex CLI: not signed in. Run `codex login`",
            ),
            (
                Some("echo 'Logged in using an API key - sk-***'"),
                "(not a ChatGPT plan)",
                "",
            ),
            (
                None,
                "Codex CLI not found",
                "Freefall could not find a trusted Codex CLI.",
            ),
        ] {
            let programs: Vec<_> = codex.map(|body| ("codex", body)).into_iter().collect();
            let (_home, config) = home(&programs);
            let Plan { state, fix: found, .. } = check(&config).await.chatgpt;
            assert!(state.ends_with(words), "{state}");
            assert_eq!(found.is_some(), !fix.is_empty(), "{state}");
            assert!(found.unwrap_or_default().starts_with(fix));
        }
        for (claude, words, fix, sign_in) in [
            (
                Some(r#"echo '{"loggedIn": false}'"#),
                ", not signed in",
                "Claude Code: not signed in. Run `claude` once in Terminal and sign in with your Claude account.",
                SignIn::No,
            ),
            (
                None,
                "Claude Code not found",
                "Freefall could not find a trusted Claude Code CLI.",
                SignIn::NotInstalled,
            ),
        ] {
            let programs: Vec<_> = claude.map(|body| ("claude", body)).into_iter().collect();
            let (_home, config) = home(&programs);
            let claude = check(&config).await.claude;
            assert!(claude.state.ends_with(words), "{}", claude.state);
            assert!(claude.fix.unwrap().starts_with(fix));
            assert_eq!(claude.sign_in, sign_in);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_gives_no_clear_answer_may_be_signed_in() {
        for body in ["exec sleep 60", "echo hm"] {
            let (_home, config) = home(&[("codex", body), ("claude", body)]);
            let report = check(&config).await;
            for plan in [&report.chatgpt, &report.claude] {
                assert!(plan.state.ends_with(", sign-in state unknown"), "{}", plan.state);
                assert_eq!(plan.fix, None, "{body}");
            }
            let both = Plans {
                chatgpt: true,
                claude: true,
            };
            assert_eq!(report.plans(), both, "{body}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn one_that_hangs_does_not_hold_up_the_others() {
        // It leaves a child that holds the pipe.
        let (_home, config) = home(&[("codex", "sleep 60 & wait"), ("claude", "exec sleep 60")]);
        let start = tokio::time::Instant::now();
        let report = check(&config).await;
        let lines = [
            "ChatGPT (codex): no answer within 5 s",
            "Claude (claude): no answer within 5 s",
        ];
        assert_eq!(report.programs[..2], lines);
        assert!(start.elapsed() < LIMIT * 2);
    }

    #[test]
    fn keeps_only_a_category_of_the_output() {
        for (text, expected) in [
            (r#"{"loggedIn": true}"#, SignIn::Yes),
            (r#"{"loggedIn": false}"#, SignIn::No),
            (r#"{"loggedIn": "yes"}"#, SignIn::Unknown),
            ("not json", SignIn::Unknown),
        ] {
            assert_eq!(of_claude(text), expected, "{text}");
        }
        assert_eq!(of_codex("Not logged in to ChatGPT"), SignIn::No);
        assert_eq!(line("X", SignIn::NotInstalled, "it"), "X: not found");
    }
}
