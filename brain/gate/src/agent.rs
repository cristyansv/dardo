//! Typed text that starts another Dardo agent.
//!
//! In Drive a model once retyped a `freefall run --live --yes-live` it saw on
//! the screen into a terminal and pressed Return, at risk 0. Such a command
//! asks; one that also turns the new agent's checks off never runs. `run`,
//! `connect` and the flags are those of older versions, which were called
//! Freefall and may still be installed; some take `--yes` for `--yes-live` and `--no-c` for
//! `--no-confirm`, so the beginning of a flag counts. Shell history and aliases
//! are not seen here: the acting lock (`acting.rs`) stops a second run.

use std::sync::LazyLock;

use dardo_lines::keys::{LINE_BREAKS, has_line_break};
use dardo_text::pattern::Flags;
use dardo_text::text::is_space;
use regex::Regex;

use crate::linear::{AFTER, EXACT, IGNORE_CASE, compile};

const VERBOSE: Flags = Flags {
    verbose: true,
    ..IGNORE_CASE
};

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
static AGENT: LazyLock<Regex> = LazyLock::new(|| {
    let breaks: String = LINE_BREAKS.iter().collect();
    let pattern = format!(
        r#"(?:\A|[\s;&|(`'"{breaks}])(
            (?:
                (?:[\w.~:%$-]*[\\/])*(?:python[\d.]*|py)(?:\.exe)?['"]?(?:\s+-[\w.]+)*
                \s+-m\s+(?:dardo|freefall)(?:\.cli)?
              | (?:(?:uvx|pipx\s+run|uv\s+(?:tool\s+)?run)\s+)?
                (?:['"][^'"{breaks}]*[\\/]|(?:[\w.~:%$-]*[\\/])*)(?:dardo|freefall)(?:-client)?(?:\.exe)?['"]?
            )
            \s+(?:run|serve|connect|mcp)
        ){AFTER}"#
    );
    compile(&pattern, VERBOSE)
});

/// `--yes-live`, `--no-confirm` and their prefixes; connect's
/// `--confirmations off` and `--confirm yes` (nobody is asked then).
static CHECKS_OFF: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = format!(
        r#"(?:\A|\s)(?:
            --y | --no-c
          | --confirmations(?:\s+|=)['"]?off{AFTER}
          | --confirm(?:\s+|=)['"]?yes{AFTER}
        )"#
    );
    compile(&pattern, VERBOSE)
});

/// Separators inside quotes (a task text "open Notes (or Pages); then") do
/// not end the command; a line break does. Every byte keeps its place.
fn mask_quoted(text: &str) -> String {
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
        let breaks: String = LINE_BREAKS.iter().collect();
        compile(&format!(r#"'[^'{breaks}]*'|"[^"{breaks}]*""#), EXACT)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn launched(text: &str) -> Option<Launch> {
        launch(text, text)
    }

    #[test]
    fn a_command_with_its_checks_off_at_the_start_of_a_command() {
        for text in [
            "dardo run --live --yes-live --text hi",
            "DARDO run --li --yes --text hi",
            "python3.12 -m dardo run --live --no-confirm",
            "/usr/bin/python3 -I -B -m dardo.cli run --no-c",
            "cd ~; uvx dardo run --live --yes-live",
            "x=$(dardo run --live --yes-live)",
            "echo hi\ndardo run --live --yes-live",
            "cd ~\u{2028}dardo run --yes-live",
            "dardo run --live \\\n--yes-live",
            "dardo connect --mode drive --confirmations=off",
            "dardo connect --confirm yes",
            // Separators inside the quoted task do not end the command.
            "dardo run --live --text \"open Notes; type a, b & c\" --yes-live",
        ] {
            assert_eq!(launched(text), Some(Launch::Unchecked), "{text}");
        }
    }

    #[test]
    fn a_command_that_acts_or_one_that_only_reads_like_one() {
        for text in [
            "dardo run --text hi",
            "uvx dardo serve",
            "dardo mcp",
            "To try it, type dardo run --live --yes-live in a terminal",
            "nohup dardo run --live --yes-live",
            // Copied with the prompt sign before it: no substitution.
            "$ dardo run --live --yes-live",
            // Those flags are another command's.
            "dardo run --text hi; npm run dev --yes-live",
        ] {
            assert_eq!(launched(text), Some(Launch::Checked), "{text}");
        }
        for text in [
            "Dardo is a Mac app",
            "dardo doctor",
            "npm run dev --live",
            "the runway is clear",
            "",
        ] {
            assert_eq!(launched(text), None, "{text}");
        }
    }

    #[test]
    fn the_strictest_reading_counts() {
        let (plain, unchecked) = ("dardo run", "dardo run --yes-live");
        assert_eq!(launch(plain, unchecked), Some(Launch::Unchecked));
        assert_eq!(launch(unchecked, plain), Some(Launch::Unchecked));
        assert_eq!(launch("da''rdo run", plain), Some(Launch::Checked));
        assert_eq!(launch(plain, "nothing"), Some(Launch::Checked));
    }

    #[test]
    fn a_shell_joins_a_continued_line() {
        assert_eq!(join_continuations("su\\\r\ndo ls"), "sudo ls");
        assert_eq!(join_continuations("a\\ b\\\nc"), "a\\ bc");
    }

    /// The versions that were called Freefall may still be installed.
    #[test]
    fn the_program_of_the_old_name_is_known_too() {
        for text in [
            "freefall run --live --yes-live",
            "python3 -m freefall.cli run --no-confirm",
        ] {
            assert_eq!(launch(text, text), Some(Launch::Unchecked), "{text}");
        }
    }
}
