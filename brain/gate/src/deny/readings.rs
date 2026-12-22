//! What a shell may make of a text before it runs it.
//!
//! It drops quotes and some backslashes, joins lines and decodes `$'...'`, so
//! `su''do`, `s\udo` and `$'\x73'udo` are all sudo. How it reads a quote
//! depends on everything before it, which the gate does not always see. So
//! the text is read in several ways and each of them is searched: one more
//! reading can only deny more.

use std::sync::LazyLock;

use regex::{Captures, Regex};

use super::bash::{self, Grammar};
use super::escapes::{decoded, is_in_names, unescaped};
use crate::linear::{EXACT, compile};

/// Between two readings. The line break ends a command, and the `;` keeps a
/// `\s` in a pattern from reaching into the next reading.
const BETWEEN: &str = "\n;\n";

/// The different readings of a text, for [`super::deny_text`] only: nothing
/// else is typed than the text itself.
pub fn normalize_for_deny(text: &str) -> String {
    static BLANK: LazyLock<Regex> = LazyLock::new(|| compile(r"\$\{IFS\}|\$IFS|\\\r?\n", EXACT));
    let text = BLANK.replace_all(text, " ");
    let chars: Vec<char> = text.chars().collect();
    let mut readings = vec![simple_strings(&text)];
    let ways: [&dyn Fn(bool) -> String; 3] = [
        &|nul_ends| bash::read(&chars, Grammar::Strict, nul_ends),
        &|nul_ends| bash::read(&chars, Grammar::Loose, nul_ends),
        &|nul_ends| every_string(&chars, nul_ends),
    ];
    for read in ways {
        // A NUL ends the string in bash, and zsh goes on after it.
        readings.extend([true, false].map(read));
    }
    let bare = distinct(readings).iter().map(|text| without_quotes(text)).collect();
    distinct(bare).join(BETWEEN)
}

fn distinct(texts: Vec<String>) -> Vec<String> {
    let mut seen = vec![];
    for text in texts {
        if !seen.contains(&text) {
            seen.push(text);
        }
    }
    seen
}

/// Quotes inside or around a bare word vanish, and so does a backslash before
/// a letter or a digit.
fn without_quotes(text: &str) -> String {
    static QUOTES: LazyLock<Regex> = LazyLock::new(|| compile(r#"'([\w./-]*)'|"([\w./-]*)""#, EXACT));
    static BACKSLASH: LazyLock<Regex> = LazyLock::new(|| compile(r"\\([A-Za-z0-9])", EXACT));
    let bare = QUOTES.replace_all(text, "$1$2");
    BACKSLASH.replace_all(&bare, "$1").into_owned()
}

/// Decodes the strings that spell a name or a path and nothing else, wherever
/// they stand. Neither a quote left open before one nor a `$'` that closes
/// another (`'a$'`) hides it from this reading.
fn simple_strings(text: &str) -> String {
    static STRING: LazyLock<Regex> =
        LazyLock::new(|| compile(r"\$'((?:[\w./-]|\\x[0-9a-fA-F]{1,2}|\\[0-7]{1,3})*)'", EXACT));
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| compile(r"\\x([0-9a-fA-F]{1,2})|\\([0-7]{1,3})", EXACT));
    let character = |number: &Captures| {
        let code = match number.get(1) {
            Some(digits) => u32::from_str_radix(digits.as_str(), 16),
            // Over 377 it is no byte, as it is to bash. That can only deny more.
            None => u32::from_str_radix(&number[2], 8),
        };
        let c = code.ok().and_then(char::from_u32);
        String::from(c.filter(|&c| c == '\0' || is_in_names(c)).unwrap_or('_'))
    };
    let string = |string: &Captures| {
        let string = NUMBER.replace_all(&string[1], character);
        string.split('\0').next().unwrap_or_default().to_owned()
    };
    STRING.replace_all(text, string).into_owned()
}

/// Decodes every `$'...'`, whatever stands around it: the text may go on
/// where another one left a quote open.
fn every_string(text: &[char], nul_ends: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let [c, after @ ..] = rest {
        rest = match rest {
            ['$', '\'', body @ ..] => match unescaped(body, '\'') {
                Some(end) => {
                    out.push_str(&decoded(&body[..end], nul_ends));
                    &body[end + 1..]
                }
                None => {
                    out.extend(rest);
                    break;
                }
            },
            ['$', '"', ..] => after,
            _ => {
                out.push(*c);
                after
            }
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_reads_as_what_a_shell_runs() {
        for (text, read) in [
            (r"$'\x73h' $'\163h' $'a\x2fb'", "sh sh a/b"),
            // What is no part of a name separates nothing.
            (r"a$'\x0a'b $'\x3b' $'\x4'", "a_b _ _"),
            (r#"ba''sh b"a"sh 'sh' s\udo"#, "bash bash sh sudo"),
            ("rm${IFS}-rf$IFS/ \\\n x", "rm -rf /   x"),
        ] {
            assert_eq!(normalize_for_deny(text), read, "{text}");
        }
    }

    #[test]
    fn each_different_reading_is_there_once() {
        assert_eq!(normalize_for_deny(r"sudo$'\x00' ls"), "sudo ls\n;\nsudo_ ls");
        let after_a_quote = r#"don't "$'\u0073'"udo"#;
        assert_eq!(
            normalize_for_deny(after_a_quote).split(BETWEEN).collect::<Vec<_>>(),
            [r#"don't "$'u0073'"udo"#, "don't sudo"]
        );
    }
}
