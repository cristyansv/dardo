//! The forms in which different spellings of a text become the same.
//!
//! The normalizer knows a newer Unicode than `tables`. What both know has the
//! same forms in every version: Unicode promises it. A character that only the
//! newer one knows stays as it is, and what is on its two sides never joins.

use std::borrow::Cow;

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};

use crate::tables::{CASEFOLDED, LETTER_RANGES, LOWERED, MARK_RANGES};
use crate::text::{in_ranges, is_format_char, is_printable_char, is_space};

/// Drawn over or under the letter before it.
fn is_mark(c: char) -> bool {
    in_ranges(MARK_RANGES, c)
}

pub fn is_letter(c: char) -> bool {
    in_ranges(LETTER_RANGES, c)
}

/// Accents joined to their letters.
fn nfc(s: &str) -> String {
    let form = ComposingNormalizerBorrowed::new_nfc();
    normalized(s, |part| form.normalize(part))
}

/// Accents apart from their letters.
fn nfd(s: &str) -> String {
    let form = DecomposingNormalizerBorrowed::new_nfd();
    normalized(s, |part| form.normalize(part))
}

/// Accents joined to their letters, and fullwidth letters, math letters and
/// ligatures as plain ones.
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

/// The text for a comparison that ignores case: `ß` and `SS` are both `ss`.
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

/// No letter, sign or space of the tables: newer than they are, a control or a
/// private character.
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
    use crate::testing::FIXTURE;

    /// FNV-1a, 64 bits.
    fn hash(text: &str) -> u64 {
        text.bytes().fold(0xCBF2_9CE4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01B3)
        })
    }

    /// As the fixture writes yes and no.
    fn say(yes: bool) -> String {
        if yes { "True".into() } else { "False".into() }
    }

    #[test]
    fn every_character_has_its_recorded_forms() {
        type Reading = fn(&str) -> String;
        let readings: [(&str, Reading); 7] = [
            ("nfc", nfc),
            ("nfd", nfd),
            ("nfkc", nfkc),
            ("casefold", casefold),
            ("without_marks", without_marks),
            ("is_mark", |c| say(c.chars().all(is_mark))),
            ("is_letter", |c| say(c.chars().all(is_letter))),
        ];
        let size = FIXTURE["block"].as_u64().unwrap() as u32;
        for (name, read) in readings {
            let blocks = FIXTURE["sweeps"][name].as_object().unwrap();
            assert!(blocks.len() > 45, "{name}: only {} blocks", blocks.len());
            for (block, recorded) in blocks {
                let first = block.parse::<u32>().unwrap() * size;
                let lines: String = (first..first + size)
                    .filter_map(char::from_u32)
                    .map(|c| read(c.encode_utf8(&mut [0; 4])) + "\n")
                    .collect();
                assert_eq!(
                    format!("{:016x}", hash(&lines)),
                    *recorded,
                    "{name}, U+{first:04X} and up"
                );
            }
        }
    }

    #[test]
    fn every_mixed_text_has_its_recorded_forms() {
        let texts = FIXTURE["texts"].as_array().unwrap();
        assert!(texts.len() >= 400);
        for row in texts {
            let row: Vec<&str> = row.as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            let forms = [nfc, nfd, nfkc, casefold, without_marks].map(|form| form(row[0]));
            assert_eq!(forms.as_slice(), &row[1..], "{:?}", row[0]);
        }
    }

    #[test]
    fn compatibility_letters_read_as_plain_ones() {
        assert_eq!(nfkc("Ｓｅｎｄ 𝐒𝐞𝐧𝐝 ﬁle"), "Send Send file");
        assert_eq!(nfkc("e\u{301}\u{a0}x"), "é x");
    }

    #[test]
    fn a_letter_folds_to_one_form_whatever_its_case() {
        for (text, folded) in [
            ("SEND", "send"),
            ("Paßwort ẞ", "passwort ss"),
            ("ΟΔΟΣ ς", "οδοσ σ"),
            ("SUBMİT", "submi\u{307}t"),
            // A capital only since Unicode 16.
            ("\u{1c89}", "\u{1c89}"),
        ] {
            assert_eq!(casefold(text), folded);
        }
    }

    #[test]
    fn marks_come_off_and_nothing_else_does() {
        assert_eq!(without_marks("submi\u{307}t eliminación"), "submit eliminacion");
        assert_eq!(without_marks("отправь"), "отправь");
    }

    #[test]
    fn a_character_the_tables_do_not_know_keeps_its_neighbours_apart() {
        // A combining mark since Unicode 16.
        assert_eq!(nfc("e\u{897}\u{301}"), "e\u{897}\u{301}");
        assert_eq!(nfc("\u{897}\u{897}e\u{301}"), "\u{897}\u{897}é");
        assert!(!is_mark('\u{897}') && is_mark('\u{301}'));
    }
}
