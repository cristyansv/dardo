//! Typed text that starts another Freefall agent.
//!
//! Under Drive a model once retyped a `freefall run --live --yes-live` it saw
//! on the screen into a terminal and pressed Return, at risk 0. Such a command
//! asks; one that also turns the new agent's checks off never runs. Versions
//! before the CLI took whole flag names only read `--yes` as `--yes-live` and
//! `--no-c` as `--no-confirm`, so prefixes still count. Shell history and
//! aliases are not seen here: the acting lock (`acting.rs`) stops a second run.

use std::sync::LazyLock;

use freefall_pycompat::pattern::{Flags, translate};
use freefall_pycompat::text::is_space;
use regex::Regex;

use crate::keys::{LINE_BREAKS, has_line_break};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Launch {
    /// With its safety checks off.
    Unchecked,
    Checked,
}

/// How the text starts another agent, if it does. `normalized` is
/// `normalize_for_deny(text)`: the text without shell obfuscation.
pub(crate) fn launch(text: &str, normalized: &str) -> Option<Launch> {
    let plain = without_continuations(text);
    let undone = without_continuations(normalized);
    let first = launch_in(&plain);
    if first == Some(Launch::Unchecked) || undone == plain {
        return first;
    }
    match launch_in(&undone) {
        Some(Launch::Unchecked) => Some(Launch::Unchecked),
        second => first.or(second),
    }
}

fn launch_in(text: &str) -> Option<Launch> {
    let masked = mask_quoted(text);
    let mut found = None;
    let mut from = 0;
    while let Some(agent) = AGENT.captures_at(text, from) {
        // Group 1 leaves out the characters around the command, which the
        // next one may need before it.
        let command = agent.get(1).expect("the group is not optional").range();
        let rest = &masked[command.end..];
        let end = rest.find(|c| ";&|`)".contains(c) || LINE_BREAKS.contains(&c));
        let args = &text[command.end..][..end.unwrap_or(rest.len())];
        if at_command_position(text, command.start) && CHECKS_OFF.is_match(args) {
            return Some(Launch::Unchecked);
        }
        found = Some(Launch::Checked);
        from = command.end;
    }
    found
}

/// The program, however it is started and spelled, and what makes it act.
/// `\b` is written out as the character before or after, so the search stays
/// linear.
static AGENT: LazyLock<Regex> = LazyLock::new(|| {
    let breaks: String = LINE_BREAKS.iter().collect();
    linear(&format!(
        r#"(?:\A|[\s;&|(`'"{breaks}])(
            (?:
                (?:[\w.~:%$-]*[\\/])*(?:python[\d.]*|py)(?:\.exe)?['"]?(?:\s+-[\w.]+)*
                \s+-m\s+freefall(?:\.cli)?
              | (?:(?:uvx|pipx\s+run|uv\s+(?:tool\s+)?run)\s+)?
                (?:['"][^'"{breaks}]*[\\/]|(?:[\w.~:%$-]*[\\/])*)freefall(?:-client)?(?:\.exe)?['"]?
            )
            \s+(?:run|serve|connect|mcp)
        )(?:[^\w]|\Z)"#
    ))
});

/// `--yes-live`, `--no-confirm` and their prefixes; connect's
/// `--confirmations off` and `--confirm yes` (nobody is asked then).
static CHECKS_OFF: LazyLock<Regex> = LazyLock::new(|| {
    linear(
        r#"(?:\A|\s)(?:
            --y | --no-c
          | --confirmations(?:\s+|=)['"]?off(?:[^\w]|\Z)
          | --confirm(?:\s+|=)['"]?yes(?:[^\w]|\Z)
        )"#,
    )
});

/// A verbose Python pattern on the engine that never gives up.
fn linear(pattern: &str) -> Regex {
    let flags = Flags {
        ignore_case: true,
        verbose: true,
        ..Flags::default()
    };
    Regex::new(&translate(pattern, flags)).expect("the pattern is a constant")
}

/// Separators inside quotes (a task text "open Notes (or Pages); then") do
/// not end the command; a line break does. Every byte keeps its place.
fn mask_quoted(text: &str) -> String {
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
        let breaks: String = LINE_BREAKS.iter().collect();
        Regex::new(&format!(r#"'[^'{breaks}]*'|"[^"{breaks}]*""#)).expect("the pattern is a constant")
    });
    let blank = |quoted: &regex::Captures| quoted[0].replace([';', '&', '|', '`', ')'], " ");
    QUOTED.replace_all(text, blank).into_owned()
}

/// Whether a shell starts a new command at `start`: the start of the text or
/// of a line, or after `;`, `&`, `|` or `$(`, also opening a subshell or a
/// backtick substitution there. Code in the middle of a sentence is not.
fn at_command_position(text: &str, start: usize) -> bool {
    let before = text[..start].trim_end_matches(|c| "'\"(`".contains(c) || is_space(c));
    let skipped = &text[before.len()..start];
    match before.chars().next_back() {
        None | Some(';' | '&' | '|') => true,
        Some('$') if skipped.starts_with('(') => true,
        Some(c) => LINE_BREAKS.contains(&c) || has_line_break(skipped),
    }
}

/// A backslash before any character that types as Return continues the command
/// on the next line: both gone, the lines are one.
fn without_continuations(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.next_if(|next| LINE_BREAKS.contains(next)).is_some() {
            continue;
        }
        out.push(c);
    }
    out
}

/// The text as the shell reads it after a backslash before a line break: `su\`
/// Return `do` is `sudo`. CR LF counts as one break.
pub(crate) fn join_continuations(text: &str) -> String {
    without_continuations(&text.replace("\\\r\n", ""))
}
