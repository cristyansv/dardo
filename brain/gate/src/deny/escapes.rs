//! What the escapes of a `$'...'` stand for: `$'\x73'udo` is sudo.

use crate::linear::is_word;

/// What a shell puts in the place of a backslash and what follows it.
enum Escape {
    /// The character with this number.
    Code(u32),
    /// A control character or a quote.
    Sign,
    /// Nothing: this is no escape, and both characters stay.
    Unknown,
}

/// The escape whose backslash stands before `rest`, and how many characters
/// of `rest` it takes.
fn escape(rest: &[char]) -> (Escape, usize) {
    let Some(&letter) = rest.first() else {
        return (Escape::Unknown, 0);
    };
    let hexadecimal = |most| match number(&rest[1..], 16, most) {
        (_, 0) => (Escape::Unknown, 1),
        (code, length) => (Escape::Code(code), 1 + length),
    };
    match letter {
        'a' | 'b' | 'e' | 'E' | 'f' | 'n' | 'r' | 't' | 'v' | '\\' | '\'' | '"' | '?' => (Escape::Sign, 1),
        'x' => hexadecimal(2),
        'u' => hexadecimal(4),
        'U' => hexadecimal(8),
        '0'..='7' => {
            let (code, length) = number(rest, 8, 3);
            (Escape::Code(code & 0xFF), length)
        }
        'c' => match rest[1..] {
            [] => (Escape::Unknown, 1),
            ['\\', '\\', ..] => (Escape::Sign, 3),
            // Control and a key: the low five bits of its first byte.
            [key, ..] => (Escape::Code(u32::from(key.to_string().as_bytes()[0]) & 0x1F), 2),
        },
        _ => (Escape::Unknown, 1),
    }
}

/// The number at the start, of `most` digits at most, and its length.
fn number(text: &[char], radix: u32, most: usize) -> (u32, usize) {
    let digits = text.iter().take(most).map_while(|c| c.to_digit(radix));
    digits.fold((0, 0), |(number, length), digit| (number * radix + digit, length + 1))
}

/// What a command name or a path is made of.
pub(super) fn is_in_names(c: char) -> bool {
    is_word(c) || matches!(c, '.' | '/' | '-')
}

/// The string that a `$'...'` with this body stands for. An escape for
/// anything but a character of a name or a path becomes `_`: a decoded `;`
/// ends no command. `nul_ends`: a NUL ends the string.
pub(super) fn decoded(body: &[char], nul_ends: bool) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let [c, after @ ..] = rest {
        let (escape, length) = match c {
            '\\' => escape(after),
            '\0' => (Escape::Code(0), 0),
            _ => {
                out.push(*c);
                rest = after;
                continue;
            }
        };
        match escape {
            Escape::Code(0) if nul_ends => break,
            // bash drops these.
            Escape::Code(0x8000_0000..) => {}
            Escape::Code(code) => out.push(char::from_u32(code).filter(|&c| is_in_names(c)).unwrap_or('_')),
            Escape::Sign => out.push('_'),
            Escape::Unknown => {
                out.push('\\');
                out.extend(&after[..length]);
            }
        }
        rest = &after[length..];
    }
    out
}

/// Where the first `sign` stands that has no backslash before it.
pub(super) fn unescaped(text: &[char], sign: char) -> Option<usize> {
    let mut at = 0;
    while let Some(&c) = text.get(at) {
        match c {
            '\\' => at += 2,
            _ if c == sign => return Some(at),
            _ => at += 1,
        }
    }
    None
}

/// Whether a `$'...'` anywhere, also one inside quotes, spells a letter or a
/// digit by its number. Nobody writes text so, but it hides a command.
pub(crate) fn spells_command(text: &str) -> bool {
    let text: Vec<char> = text.chars().collect();
    let mut strings = (0..text.len()).filter_map(|i| text[i..].strip_prefix(&['$', '\'']));
    strings.any(spells_a_letter)
}

/// The same for one string: `body` and what follows it.
fn spells_a_letter(mut body: &[char]) -> bool {
    while let [c, rest @ ..] = body {
        body = match (c, rest) {
            ('\'', _) => return false,
            ('\\', ['x' | 'u' | 'U' | '0'..='7', ..]) => {
                let (escape, length) = escape(rest);
                let spelled = |code| char::from_u32(code).is_some_and(|c| c.is_ascii_alphanumeric());
                if matches!(escape, Escape::Code(code) if spelled(code)) {
                    return true;
                }
                &rest[length..]
            }
            ('\\', [_, rest @ ..]) => rest,
            _ => rest,
        };
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(body: &str, nul_ends: bool) -> String {
        decoded(&body.chars().collect::<Vec<_>>(), nul_ends)
    }

    #[test]
    fn a_string_stands_for_what_bash_makes_of_it() {
        for (body, string) in [
            ("a b;c", "a b;c"),
            (r"\x73\163\u0073\u73\U00000073", "sssss"),
            (r"\x4", "_"),
            // Of an octal number, the low eight bits.
            (r"\563", "s"),
            (r"\n\t\'", "___"),
            (r"\x\z", r"\x\z"),
            // Numbers that no character has, and two that bash drops.
            (r"\U00110000\uD800", "__"),
            (r"a\UFFFFFFFFb\U80000000c", "abc"),
            (r"\U7FFFFFFF", "_"),
            (r"\cA", "_"),
            (r"\c\u0041", "_u0041"),
            (r"\c\\x", "_x"),
            (r"\c\'", "_'"),
            (r"a\c", r"a\c"),
        ] {
            assert_eq!(read(body, true), string, "{body}");
        }
    }

    #[test]
    fn a_nul_ends_the_string_or_stands_in_it() {
        for nul in [
            r"\0", r"\x0", r"\x00", r"\000", r"\400", r"\u0", r"\c@", r"\c`", r"\c ", "\0",
        ] {
            let body = format!("a{nul};b");
            assert_eq!(read(&body, true), "a", "{body}");
            assert_eq!(read(&body, false), "a_;b", "{body}");
        }
    }

    #[test]
    fn a_letter_or_a_digit_spelled_by_its_number_is_told() {
        for text in [
            r"$'\x73'udo",
            r"x $'\163'",
            r"$'\u0041'",
            r"$'\x31'",
            r"$'a$'\x41'",
            r#""$'\x41'""#,
        ] {
            assert!(spells_command(text), "{text}");
        }
        for text in [
            r"echo \x73",
            r"$'\\x41'",
            r"$'\u00e9'",
            r"$'\0'",
            r"$'\cA'",
            r"$'\n\t\r'",
            r"$'\U0000007e' $'\x20'",
            r"$'\x1b[0m' $'\033[1m' $'\e[31m'",
            r#"'a$' "$'\x3b'""#,
            r"echo $'It\x27s done'",
            r"$'it\'s'",
            r#"sed $'s/\x27/"/g' f"#,
            r"cut -d $'\x3a' -f1",
        ] {
            assert!(!spells_command(text), "{text}");
        }
    }
}
