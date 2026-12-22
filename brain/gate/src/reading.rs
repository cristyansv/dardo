//! How a word check reads the text an app shows: as a person sees it, not as
//! it is spelled.

use std::sync::LazyLock;

use freefall_text::unicode::{casefold, nfkc};
use regex::Regex;

use crate::linear::{EXACT, compile};

/// What an app (or a page) can put inside a word unseen: zero-width spaces and
/// joiners, soft hyphens, fillers and the other format marks. The inside of a
/// class.
pub(crate) const INVISIBLE: &str = "\u{ad}\u{34f}\u{61c}\u{115f}\u{1160}\u{17b4}\u{17b5}\u{180b}-\u{180f}\
    \u{200b}-\u{200f}\u{202a}-\u{202e}\u{2060}-\u{206f}\u{3164}\u{fe00}-\u{fe0f}\u{feff}\u{ffa0}";

/// Compatibility forms folded (fullwidth Ｓｅｎｄ, math 𝐒𝐞𝐧𝐝 and ligatures become
/// Send; accents are joined to their letters), case folded (Paßwort becomes
/// passwort) and invisible characters dropped.
pub(crate) fn normalize(text: &str) -> String {
    static UNSEEN: LazyLock<Regex> = LazyLock::new(|| compile(&format!("[{INVISIBLE}]"), EXACT));
    casefold(&UNSEEN.replace_all(&nfkc(text), ""))
}

/// Whether `found` holds for a normalized text in any reading: itself, `bare`
/// (the same without accents: casefolded Turkish "submi̇t" is submit), and
/// both with lookalike letters as the Latin ones they imitate. Each reading is
/// a copy: accented words (eliminación), Devanagari vowel signs and Russian
/// words need what the other copies lose.
pub(crate) fn in_any_reading(text: &str, bare: &str, found: impl Fn(&str) -> bool) -> bool {
    let either = |t: &str| found(t) || (!t.is_ascii() && found(&as_latin(t)));
    either(text) || (bare != text && either(bare))
}

fn as_latin(text: &str) -> String {
    text.chars().map(latin_lookalike).collect()
}

/// Cyrillic and Greek letters drawn like Latin ones: "Ѕеnd" (Cyrillic Ѕ, е)
/// reads as Send.
fn latin_lookalike(c: char) -> char {
    match c {
        'з' => '3',
        'а' | 'α' => 'a',
        'в' | 'β' => 'b',
        'с' | 'ϲ' => 'c',
        'ԁ' => 'd',
        'е' | 'ё' | 'ε' => 'e',
        'н' | 'һ' => 'h',
        'і' | 'ї' | 'ι' => 'i',
        'ј' | 'ϳ' => 'j',
        'к' | 'κ' => 'k',
        'ӏ' => 'l',
        'м' => 'm',
        'η' => 'n',
        'о' | 'ο' => 'o',
        'р' | 'ρ' => 'p',
        'ԛ' => 'q',
        'ѕ' => 's',
        'т' | 'τ' => 't',
        'υ' => 'u',
        'ν' => 'v',
        'ԝ' => 'w',
        'х' | 'χ' => 'x',
        'у' => 'y',
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use freefall_text::unicode::without_marks;

    use super::*;
    use crate::testing::words;

    #[test]
    fn a_text_reads_in_the_four_recorded_ways() {
        let fixture = words();
        let rows = fixture["readings"].as_array().unwrap();
        assert!(rows.len() >= 500);
        for row in rows {
            let text = normalize(row[0].as_str().unwrap());
            let bare = without_marks(&text);
            let got = [text.clone(), bare.clone(), as_latin(&text), as_latin(&bare)];
            assert_eq!(serde_json::to_value(got).unwrap(), row[1], "{}", row[0]);
        }
    }

    #[test]
    fn only_the_recorded_characters_are_unseen_or_taken_for_another() {
        let fixture = words();
        let unseen = fixture["unseen"].as_str().unwrap();
        let char_of = |text: &str| text.chars().next().unwrap();
        let lookalikes = fixture["lookalikes"].as_object().unwrap().iter();
        let lookalikes: HashMap<char, char> = lookalikes
            .map(|(look, latin)| (char_of(look), char_of(latin.as_str().unwrap())))
            .collect();
        assert!(unseen.chars().count() > 50 && lookalikes.len() > 30);
        for c in '\0'..=char::MAX {
            let hides = normalize(&String::from_iter(['s', 'e', c, 'n', 'd'])) == "send";
            assert_eq!(hides, unseen.contains(c), "{c:?}");
            assert_eq!(latin_lookalike(c), *lookalikes.get(&c).unwrap_or(&c), "{c:?}");
        }
    }
}
