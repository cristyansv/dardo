//! Strings by the characters of `tables`: their white space, their digits,
//! their lower case.
//!
//! A length and a place in a string count characters, not bytes.

use std::cmp::Ordering;

use crate::tables::{DIGIT_VALUES, FORMAT_RANGES, LOWERED, NFKC_URL_DELIMS, PRINTABLE_RANGES, SPACE_RANGES};

pub(crate) fn in_ranges(ranges: &[(u32, u32)], c: char) -> bool {
    let c = u32::from(c);
    let side = |&(first, last): &(u32, u32)| match () {
        _ if c < first => Ordering::Greater,
        _ if c > last => Ordering::Less,
        _ => Ordering::Equal,
    };
    ranges.binary_search_by(side).is_ok()
}

/// Every kind of white space, with the separators U+001C to U+001F.
pub fn is_space(c: char) -> bool {
    in_ranges(SPACE_RANGES, c)
}

/// Not for controls, format characters, unassigned characters and any space
/// but the plain one.
pub fn is_printable_char(c: char) -> bool {
    in_ranges(PRINTABLE_RANGES, c)
}

/// A character outside ASCII that a program may read as `/`, `?`, `#`, `@` or
/// `:`, so a host name with it is not what it seems.
pub fn nfkc_has_url_delimiter(c: char) -> bool {
    in_ranges(NFKC_URL_DELIMS, c)
}

/// Zero-width space and joiners, the soft hyphen, direction marks.
pub fn is_format_char(c: char) -> bool {
    in_ranges(FORMAT_RANGES, c)
}

pub fn is_printable(s: &str) -> bool {
    s.chars().all(is_printable_char)
}

/// The value of a decimal digit of any script.
pub fn digit_value(c: char) -> Option<u32> {
    let c = u32::from(c);
    let i = DIGIT_VALUES.partition_point(|&(_, last, _)| last < c);
    let &(first, _, value) = DIGIT_VALUES.get(i)?;
    (c >= first).then(|| value + (c - first))
}

/// The text without white space at its ends.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

pub fn lstrip(s: &str) -> &str {
    s.trim_start_matches(is_space)
}

pub fn rstrip(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// The words between white space.
pub fn split(s: &str) -> Vec<&str> {
    s.split(is_space).filter(|part| !part.is_empty()).collect()
}

/// The words with one space between them.
pub fn squash(s: &str) -> String {
    split(s).join(" ")
}

pub fn len(s: &str) -> usize {
    s.chars().count()
}

/// The first `n` characters.
pub fn prefix(s: &str, n: usize) -> &str {
    &s[..byte_at(s, n)]
}

/// What there is to read in it, on one line, and at most `n` characters of
/// that.
pub fn on_one_line(s: &str, n: usize) -> String {
    let line = squash(s);
    line.chars().filter(|&c| is_printable_char(c)).take(n).collect()
}

/// All but the first `n` characters.
pub fn suffix(s: &str, n: usize) -> &str {
    &s[byte_at(s, n)..]
}

fn byte_at(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map_or(s.len(), |(i, _)| i)
}

/// The text in lower case.
///
/// Rust knows a newer Unicode. A capital that is none in the tables stays as
/// it is, and Rust lowers what is between two of those, which it does as the
/// tables say. Only a final sigma beside a character newer than the tables can
/// come out as the other sigma, and no name of a key has one.
pub fn lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = 0;
    for (i, c) in s.char_indices() {
        if !in_ranges(LOWERED, c) && !c.to_lowercase().eq([c]) {
            out.push_str(&s[start..i].to_lowercase());
            out.push(c);
            start = i + c.len_utf8();
        }
    }
    out.push_str(&s[start..].to_lowercase());
    out
}

fn ascii_digits(s: &str) -> Option<String> {
    s.chars()
        .map(|c| match digit_value(c) {
            Some(value) => char::from_digit(value, 10),
            None => c.is_ascii().then_some(c),
        })
        .collect()
}

/// The number that a text matched by `-?\d+(?:\.\d+)?` stands for.
pub fn float(s: &str) -> Option<f64> {
    ascii_digits(s)?.parse().ok()
}

/// The number that a text matched by `\d+` stands for.
pub fn int(s: &str) -> Option<i64> {
    ascii_digits(s)?.parse().ok()
}

/// The nearest whole number, and the even one of two.
pub fn round(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// The text in quotes for a message, on one line and with everything in it to
/// be seen: `'a\n\u200b'`.
pub fn quoted(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str(r"\\"),
            '\t' => out.push_str(r"\t"),
            '\n' => out.push_str(r"\n"),
            '\r' => out.push_str(r"\r"),
            c if c == quote => out.extend(['\\', c]),
            c if is_printable_char(c) => out.push(c),
            c => out.push_str(&match u32::from(c) {
                code @ ..=0xFF => format!(r"\x{code:02x}"),
                code @ ..=0xFFFF => format!(r"\u{code:04x}"),
                code => format!(r"\U{code:08x}"),
            }),
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{every_character, recorded};

    #[test]
    fn only_the_recorded_characters_have_a_lower_case() {
        let mut every = every_character();
        every.retain(|c| lower(c.encode_utf8(&mut [0; 4])) != c.to_string());
        assert_eq!(every, recorded(&["classes", "lowered"]));
    }

    #[test]
    fn lower_case_depends_on_the_letters_around() {
        for (text, low) in [
            ("CMD", "cmd"),
            ("\u{130}", "i\u{307}"),
            ("A\u{3a3}", "a\u{3c2}"),
            ("\u{3a3}A", "\u{3c3}a"),
            ("\u{212a}", "k"),
            // A capital only since Unicode 16.
            ("A\u{1c89}B", "a\u{1c89}b"),
        ] {
            assert_eq!(lower(text), low, "{text}");
        }
    }

    #[test]
    fn quotes_show_what_a_text_hides() {
        for (text, shown) in [
            ("a'b", r#""a'b""#),
            ("a'b\"", r#"'a\'b"'"#),
            ("a\\b\t\r\n", r"'a\\b\t\r\n'"),
            (
                "x\u{200b}\x1c\u{e9}\u{ad}\u{10ffff}",
                "'x\\u200b\\x1c\u{e9}\\xad\\U0010ffff'",
            ),
        ] {
            assert_eq!(quoted(text), shown);
        }
    }

    #[test]
    fn white_space_and_digits_of_any_script_count() {
        assert_eq!(strip("\x1c a \u{85}"), "a");
        assert_eq!((lstrip(" a "), rstrip(" a ")), ("a ", " a"));
        assert_eq!(split("a\x1fb  c"), ["a", "b", "c"]);
        assert_eq!(squash(" a\n b "), "a b");
        assert!(is_printable("") && is_printable("a b") && !is_printable("a\u{200b}"));
        assert_eq!((digit_value('٣'), digit_value('a')), (Some(3), None));
        assert_eq!((float("-١٢.5"), int("٣4"), int("x")), (Some(-12.5), Some(34), None));
    }

    #[test]
    fn halves_round_to_the_even_number() {
        assert_eq!([2.5, 3.5, -0.5].map(round), [2, 4, 0]);
    }

    #[test]
    fn a_text_is_cut_between_characters() {
        assert_eq!((prefix("héllo", 2), suffix("héllo", 2)), ("hé", "llo"));
        assert_eq!((prefix("hé", 9), suffix("hé", 9), len("hé")), ("hé", "", 2));
        assert_eq!(on_one_line(" hé\n l\u{200b}lo ", 4), "hé l");
    }
}
