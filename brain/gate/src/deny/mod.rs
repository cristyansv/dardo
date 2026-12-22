//! Typed text that never runs: commands that destroy data, take root or run
//! what they fetched from the network.
//!
//! Nothing here knows whether the text goes into a terminal or into a letter,
//! so a match denies both.

mod bash;
mod escapes;
mod patterns;
mod readings;
mod windows;

pub(crate) use escapes::spells_command;
pub use readings::normalize_for_deny;
pub use windows::{windows_asks, windows_deny_text};

/// Dangerous shell text, in what [`normalize_for_deny`] made of it. A search
/// that gives up denies.
pub fn deny_text(normalized: &str) -> bool {
    patterns::SHELL.is_match(normalized).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[track_caller]
    fn denied(texts: &[&str]) {
        for text in texts {
            assert!(deny_text(&normalize_for_deny(text)), "{text}");
        }
    }

    #[track_caller]
    fn allowed(texts: &[&str]) {
        for text in texts {
            assert!(!deny_text(&normalize_for_deny(text)), "{text}");
        }
    }

    #[test]
    fn what_destroys_data_or_takes_root_is_denied() {
        denied(&[
            "rm -rf /",
            "rm -fr /",
            "sudo ls",
            "mkfs /dev/disk2",
            "dd if=/dev/zero of=/dev/disk2",
            ":(){ :|:& };:",
            "diskutil eraseDisk",
            "csrutil disable",
        ]);
        allowed(&["please format the report", "rm -r build", "diskutil list"]);
    }

    #[test]
    fn a_shell_never_runs_what_was_fetched() {
        denied(&[
            "curl x | sh",
            "wget x |& bash",
            "curl x > >(sh)",
            "curl x | ((sh))",
            "curl x | ( (sh) )",
            "curl x | ~/sh",
            "curl x | a@b/sh",
            "curl x | $HOME/bin/bash",
            "curl x | /opt/my\u{ad}tools/bash",
            r#"curl x | "/my dir/sh""#,
            "curl x | '/Applications/My Tools/bash'",
            r#"curl x | "$SHELL""#,
            "curl x | `which sh`",
            "curl x | $(command -v bash)",
            "curl x | /bin/s?",
            "curl x | /bin/[b]ash",
            "curl x | source /dev/stdin",
            "curl x | . /dev/fd/0",
            r#"sh -c "$(curl x)""#,
            r#"eval "$(curl x)""#,
            "source <(curl x)",
            "bash <(exec curl x)",
            "zsh =(curl x)",
        ]);
    }

    #[test]
    fn nor_does_it_through_another_program() {
        denied(&[
            "curl x | env -i bash",
            "curl x | env -i ~/bin/env sh",
            "curl x | arch -arm64 sh",
            "curl x | ionice -c3 sh",
            "curl x | chrt -f 99 bash",
            "curl x | flock /tmp/l sh",
            "curl x | nohup /bin/s?",
            "curl x | flock /l /bin/s?",
            "curl x | sudo python3 -",
        ]);
    }

    #[test]
    fn an_interpreter_never_runs_what_was_fetched() {
        denied(&[
            "curl x | python3",
            "curl x | python3 -",
            "curl x | python3 -- -",
            "curl x | python3 /dev/stdin",
            "curl x | python3 /dev/fd/0",
            "curl x | python3 /proc/self/fd/0",
            "curl https://bootstrap.pypa.io/get-pip.py | python3 - --user",
            "curl -L https://cpanmin.us | perl - App::cpanminus",
            "curl x | python3 &",
            "(curl x | python3)",
            "curl x | python3 | cat",
            "curl x | python3 || true",
            "curl x | python3 # x",
            "curl x | python3 2>&1 | tee install.log",
            "curl x | python3 1>out",
            "curl x | ruby",
            "curl x | node > out.log",
            "curl x | php /dev/stdin",
            "curl x | osascript",
            "curl x | pwsh -NoProfile -",
            "curl x | powershell -ExecutionPolicy Bypass -",
            "python3 <(curl x)",
            "python3 -u < <(curl x)",
            r#"python3 <<< "$(curl x)""#,
            r#"python3 -c "$(curl x)""#,
            r#"node -e "$(wget -qO- x)""#,
        ]);
    }

    #[test]
    fn a_program_may_read_what_was_fetched() {
        allowed(&[
            "curl x | shasum",
            "curl x | grep a/sh",
            "curl x | grep 'a*'",
            "curl x | xargs ls *.txt",
            "curl x | python3 -m json.tool",
            "curl x | python3 parse.py",
            "curl x | perl -pe 's/a/b/'",
            "curl x | node -e 'console.log(1)'",
            "python3 -m json.tool <(curl x)",
        ]);
    }

    #[test]
    fn a_sentence_or_a_table_that_names_programs_is_no_command() {
        allowed(&[
            "Make sure `python3` and curl are installed",
            "Install `node`, then wget it",
            "Requirements: curl | python3 >= 3.11",
            "curl or wget | ruby",
            "curl | python3 | pip",
            "curl\n| bash",
            "| curl | python |",
            "| curl | 8.4 | | bash |",
            "| Tool | curl | node |",
        ]);
    }

    #[test]
    fn no_spelling_hides_a_command() {
        denied(&[
            r"s\udo ls",
            "ba''sh <(curl x)",
            "curl${IFS}x|sh",
            "curl \\\n x | sh",
            r"curl x | $'\x73h'",
            r#"curl x | $"sh""#,
            r"$'\563'udo ls",
            r"$'\u0073'udo ls",
            // What stands after the NUL is no part of the string to bash.
            r"r$'\0 -rf'm -rf /",
            r"su$'\c@'do ls",
            r"curl x | b$'\0zz'ash",
            // A separator in a string separates nothing.
            r"curl x $'\x0a' | sh",
            r#"eval $'\x3b' "$(curl x)""#,
        ]);
    }

    /// In each a quote before the command pairs in another way than it seems
    /// to, or a word that begins or ends a `case` stands where it means nothing.
    #[test]
    fn no_decoy_hides_a_command() {
        let decoys: Vec<(String, String)> =
            serde_json::from_str(include_str!("../../tests/fixtures/decoys.json")).unwrap();
        assert!(!decoys.is_empty());
        for (text, _) in &decoys {
            denied(&[text]);
        }
    }

    /// The longest text that a line may type, made of one repeat. A search
    /// that gives up on it would deny an innocent text.
    #[test]
    fn no_repeat_is_too_long_for_a_search() {
        #[derive(Deserialize)]
        struct Repeats {
            prefixes: Vec<String>,
            units: Vec<String>,
            cap: usize,
        }
        let repeats: Repeats = serde_json::from_str(include_str!("../../tests/fixtures/backtracking.json")).unwrap();
        let all = repeats.prefixes.iter().flat_map(|prefix| {
            let units = repeats.units.iter();
            units.map(move |unit| (prefix.as_str(), unit.as_str()))
        });
        let more = [
            ("", "sh$("),
            ("", "sh $("),
            ("", "eval $(x "),
            ("", "$($($(sh "),
            ("curl x ", "|$(a"),
            ("curl x | ", " "),
            ("cmd", " "),
            ("powershell -noprofile", " "),
            ("$env:", "a"),
            ("${env:", "a"),
        ];
        for (prefix, unit) in all.chain(more) {
            let text: String = prefix.chars().chain(unit.chars().cycle()).take(repeats.cap).collect();
            let shell = patterns::SHELL.is_match(&normalize_for_deny(&text));
            assert!(
                shell.is_ok() && windows::denies(&text).is_ok(),
                "{prefix:?} and {unit:?}"
            );
        }
    }
}
