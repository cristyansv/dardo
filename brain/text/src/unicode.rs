//! Python's `unicodedata.normalize()` and `str.casefold()`, with the Unicode
//! version of the Python the app ships (`pyunicode.rs`).
//!
//! The normalizer knows a newer Unicode. Characters both know normalize the
//! same way in every version (Unicode promises it), so only a character
//! Python does not know needs care: it stays as it is and nothing around it
//! combines with it, as in Python.

use std::borrow::Cow;

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};

use crate::pyclass::LOWERED;
use crate::pyunicode::{CASEFOLDED, LETTER_RANGES, MARK_RANGES};
use crate::text::{in_ranges, is_format_char, is_printable_char, is_space};

/// `unicodedata.category(c) == "Mn"`: a mark drawn over or under the letter
/// before it.
pub fn is_mark(c: char) -> bool {
    in_ranges(MARK_RANGES, c)
}

/// `c.isalpha()`.
pub fn is_letter(c: char) -> bool {
    in_ranges(LETTER_RANGES, c)
}

/// `unicodedata.normalize("NFC", s)`: accents joined to their letters.
pub fn nfc(s: &str) -> String {
    let form = ComposingNormalizerBorrowed::new_nfc();
    normalized(s, |part| form.normalize(part))
}

/// `unicodedata.normalize("NFD", s)`: accents apart from their letters.
pub fn nfd(s: &str) -> String {
    let form = DecomposingNormalizerBorrowed::new_nfd();
    normalized(s, |part| form.normalize(part))
}

/// `unicodedata.normalize("NFKC", s)`: also fullwidth, math and other
/// compatibility letters as plain ones.
pub fn nfkc(s: &str) -> String {
    let form = ComposingNormalizerBorrowed::new_nfkc();
    normalized(s, |part| form.normalize(part))
}

/// The text without its accents and other marks: `é` is `e`.
pub fn without_marks(s: &str) -> String {
    if s.is_ascii() {
        return s.to_owned();
    }
    let bare: String = nfd(s).chars().filter(|&c| !is_mark(c)).collect();
    nfc(&bare)
}

/// `s.casefold()`.
pub fn casefold(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match CASEFOLDED.binary_search_by_key(&c, |&(from, _)| from) {
            Ok(i) => out.push_str(CASEFOLDED[i].1),
            Err(_) if in_ranges(LOWERED, c) => out.extend(c.to_lowercase()),
            Err(_) => out.push(c),
        }
    }
    out
}

/// A character Python has no letter, sign or space for: one newer than its
/// tables, a control or a private one.
fn stands_alone(c: char) -> bool {
    !is_printable_char(c) && !is_format_char(c) && !is_space(c)
}

fn normalized<'a>(s: &'a str, form: impl Fn(&'a str) -> Cow<'a, str>) -> String {
    if s.is_ascii() {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    for part in s.split_inclusive(stands_alone) {
        let known = part.trim_end_matches(stands_alone);
        out.push_str(&form(known));
        out.push_str(&part[known.len()..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compatibility_letters_read_as_plain_ones() {
        assert_eq!(nfkc("Ｓｅｎｄ 𝐒𝐞𝐧𝐝 ﬁle"), "Send Send file");
        assert_eq!(nfkc("e\u{301}\u{a0}x"), "é x");
        assert_eq!((nfd("é"), nfc("e\u{301}")), ("e\u{301}".into(), "é".into()));
    }

    #[test]
    fn case_folds_like_python() {
        assert_eq!(casefold("SEND"), "send");
        assert_eq!(casefold("Paßwort ẞ"), "passwort ss");
        assert_eq!(casefold("ΟΔΟΣ ς"), "οδοσ σ");
        assert_eq!(casefold("SUBMİT"), "submi\u{307}t");
        assert_eq!(casefold("\u{1c89}"), "\u{1c89}", "a capital only since Unicode 16");
    }

    #[test]
    fn marks_come_off_and_nothing_else_does() {
        assert_eq!(without_marks("submi\u{307}t eliminación"), "submit eliminacion");
        assert_eq!(without_marks("отправь"), "отправь");
    }

    #[test]
    fn a_character_python_does_not_know_keeps_its_neighbours_apart() {
        // U+0897 is a combining mark since Unicode 16.
        assert_eq!(nfc("e\u{897}\u{301}"), "e\u{897}\u{301}");
        assert_eq!(nfc("\u{897}\u{897}e\u{301}"), "\u{897}\u{897}é");
        assert!(!is_mark('\u{897}') && is_mark('\u{301}') && is_letter('é') && !is_letter('1'));
    }
}
