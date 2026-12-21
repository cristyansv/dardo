//! Whose plan can be used here: what `freefall doctor` says about the agent
//! programs the user signed in to.
//!
//! Each program is asked through its own status command. What it prints can
//! hold an email address or part of a key, so only a category is kept.

use std::process::Output;
use std::time::Duration;

use freefall_kernel::Config;
use freefall_kernel::config::split_spec;
use futures_util::future::join3;
use serde_json::Value;

use crate::claude_process::ClaudeCode;
use crate::codex::{self, SIGN_IN_HINT};
use crate::json::json_in;
use crate::program::{CAN_TRUST, Program, Programs};

const LIMIT: Duration = Duration::from_secs(5);

pub struct Report {
    /// One line for each program.
    pub programs: [String; 3],
    /// Whether the ChatGPT plan can be used.
    pub chatgpt: String,
    /// What to do, when the settings use that plan and it cannot work.
    pub fix: Option<String>,
}

/// Asks all of them at once.
pub async fn check(config: &Config) -> Report {
    let programs = Programs::new(&config.env);
    let (codex, claude) = (
        codex::find(&config.env, &config.codex_bin),
        ClaudeCode::new(&config.env).find().ok(),
    );
    let agy = programs.find("agy", None);
    let (chatgpt, claude, antigravity) = join3(
        status(codex.as_ref(), &["login", "status"], of_codex),
        status(claude.as_ref(), &["auth", "status"], of_claude),
        status(agy.as_ref(), &["login", "--status"], |_| SignIn::Yes),
    )
    .await;
    let (plan, fix) = chatgpt_plan(config, codex.as_ref(), chatgpt);
    Report {
        programs: [
            line("ChatGPT (codex)", chatgpt, "provider chatgpt: (no API key)"),
            line(
                "Claude (claude)",
                claude,
                "provider claude-code: (runs your own Claude Code CLI, no API key)",
            ),
            line(
                "Antigravity (agy)",
                antigravity,
                "a Gemini API key (no Antigravity route yet)",
            ),
        ],
        chatgpt: plan,
        fix,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SignIn {
    Yes,
    WithApiKey,
    No,
    Unknown,
    NoAnswer,
    NotInstalled,
}

/// `read` tells it from the output of a command that succeeded. All of them
/// fail when nobody is signed in.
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

fn line(account: &str, state: SignIn, route: &str) -> String {
    let words = match state {
        SignIn::Yes => return format!("{account}: signed in; use {route}"),
        SignIn::WithApiKey => "signed in with an API key",
        SignIn::No => "not signed in",
        SignIn::Unknown => "sign-in state unknown",
        SignIn::NoAnswer => return format!("{account}: no answer within {} s", LIMIT.as_secs()),
        SignIn::NotInstalled => "not found",
    };
    format!("{account}: {words}")
}

fn chatgpt_plan(config: &Config, codex: Option<&Program>, state: SignIn) -> (String, Option<String>) {
    let selected = matches!(split_spec(&config.provider).0.as_str(), "chatgpt" | "codex");
    let Some(codex) = codex else {
        let line = if CAN_TRUST {
            "Codex CLI not found (optional: lets Freefall use your ChatGPT plan, provider chatgpt:)"
        } else {
            "Codex CLI lookup skipped (file ownership checks unavailable on this platform)"
        };
        return (line.into(), selected.then(|| codex::MISSING.into()));
    };
    let words = match state {
        SignIn::Yes => "signed in with ChatGPT",
        SignIn::WithApiKey => "signed in with an API key (not a ChatGPT plan)",
        SignIn::No => "not signed in",
        _ => "sign-in state unknown",
    };
    let then = if selected {
        "selected"
    } else {
        "use it with --provider chatgpt:"
    };
    let works = matches!(state, SignIn::Yes | SignIn::WithApiKey);
    let fix = (selected && !works)
        .then(|| format!("The ChatGPT plan is selected but the Codex CLI is {words}. {SIGN_IN_HINT}"));
    (format!("Codex CLI at {}, {words}; {then}", codex.path().display()), fix)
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
            ("agy", r#"[ "$*" = "login --status" ]"#),
        ]);
        let report = check(&config).await;
        let expected = [
            "ChatGPT (codex): signed in; use provider chatgpt: (no API key)",
            "Claude (claude): signed in; use provider claude-code: (runs your own Claude Code CLI, no API key)",
            "Antigravity (agy): signed in; use a Gemini API key (no Antigravity route yet)",
        ];
        assert_eq!(report.programs, expected);
        let codex = home.path().join(".local/bin/codex");
        let plan = format!(
            "Codex CLI at {}, signed in with ChatGPT; use it with --provider chatgpt:",
            codex.display()
        );
        assert_eq!((report.chatgpt, report.fix), (plan, None));
    }

    #[tokio::test]
    async fn a_selected_plan_that_cannot_work_says_what_to_do() {
        let install = "Freefall could not find a trusted Codex CLI.";
        for (codex, words, fix) in [
            (
                Some("echo 'Logged in using ChatGPT'; exit 1"),
                "not signed in; selected",
                "is not signed in. Run `codex login`",
            ),
            (
                Some("echo hm"),
                "sign-in state unknown; selected",
                "is sign-in state unknown. Run `codex login`",
            ),
            (
                Some("echo 'Logged in using an API key - sk-***'"),
                "(not a ChatGPT plan); selected",
                "",
            ),
            (None, "Codex CLI not found", install),
        ] {
            let programs: Vec<_> = codex.map(|body| ("codex", body)).into_iter().collect();
            let (_home, mut config) = home(&programs);
            for provider in ["chatgpt:", "codex:", "fake:demo"] {
                config.provider = provider.into();
                let report = check(&config).await;
                let expected = if provider == "fake:demo" { "" } else { fix };
                assert_eq!(report.fix.is_some(), !expected.is_empty(), "{provider} {words}");
                assert!(report.fix.unwrap_or_default().contains(expected));
                assert!(
                    report.chatgpt.contains(words.trim_end_matches("; selected")),
                    "{}",
                    report.chatgpt
                );
            }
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
