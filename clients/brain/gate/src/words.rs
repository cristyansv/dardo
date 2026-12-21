//! What the words of a name or a line say without a model: an action that asks
//! first, a button that backs out, a request, a field that takes secrets.
//!
//! No network, instant, and conservative on purpose: the check the gate falls
//! back to when no decider answers, and its floor under one that does.

use std::sync::LazyLock;

use freefall_pycompat::pattern::{Flags, translate};
use freefall_pycompat::pyclass::WORD;
use freefall_pycompat::unicode::without_marks;
use regex::{Captures, Regex};

use crate::reading::{in_any_reading, normalize};
use crate::word_tables as tables;

static RISKY: LazyLock<Regex> = LazyLock::new(|| any_of(tables::RISKY, tables::RISKY_ANYWHERE, IGNORE_CASE));
static MILD: LazyLock<Regex> = LazyLock::new(|| any_of(tables::MILD, &[], IGNORE_CASE));
static IMPERATIVE: LazyLock<Regex> =
    LazyLock::new(|| any_of(tables::IMPERATIVE, tables::IMPERATIVE_ANYWHERE, IGNORE_CASE));
static SENSITIVE: LazyLock<Regex> =
    LazyLock::new(|| any_of(tables::SENSITIVE, tables::SENSITIVE_ANYWHERE, Flags::default()));
static BACKS_OUT: LazyLock<Regex> = LazyLock::new(|| {
    let exact = piece(tables::BACKS_OUT, IGNORE_CASE);
    let start = piece(tables::BACKS_OUT_AT_START, IGNORE_CASE);
    compile(&format!(r"\A(?:{exact}|{start}(?:[^{WORD}\n].*)?)\n?\z"))
});

const IGNORE_CASE: Flags = Flags {
    ignore_case: true,
    multiline: false,
    verbose: false,
    dotall: false,
};

/// Any of the words in `whole` on their own, or any in `anywhere`. Python's
/// `\b` is spelled out as the character next to the word: every word starts
/// and ends with a word character, and without look-around the search is
/// linear and cannot fail.
fn any_of(whole: &[&str], anywhere: &[&str], flags: Flags) -> Regex {
    let whole = piece(whole, flags);
    let anywhere = match anywhere {
        [] => String::new(),
        words => format!("|{}", piece(words, flags)),
    };
    compile(&format!(r"(?:\A|[^{WORD}]){whole}(?:[^{WORD}]|\z){anywhere}"))
}

fn piece(words: &[&str], flags: Flags) -> String {
    format!("(?:{})", translate(&words.join("|"), flags))
}

fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the words are constants")
}

/// A word for an action that sends, deletes, pays or signs in. Read without
/// accents and lookalike letters too (SUBMİT, Cyrillic Ѕ). An underscore is a
/// space: `send_button` may be the only name an icon button has.
pub fn risky(text: &str) -> bool {
    let text = normalize(text).replace('_', " ");
    let bare = without_marks(&without_paid(&text));
    in_any_reading(&text, &bare, |t| RISKY.is_match(t))
}

/// Spanish "pagó" (paid) without its accent would read as "pago" (payment).
fn without_paid(text: &str) -> String {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| compile(&format!("[{WORD}]+")));
    const PAID: &str = "pagó";
    if !text.contains(PAID) {
        return text.to_owned();
    }
    let keep = |word: &Captures| if &word[0] == PAID { " ".into() } else { word[0].to_owned() };
    WORDS.replace_all(text, keep).into_owned()
}

/// How risky the words are, 0 to `levels - 1`.
pub fn risk_level(text: &str, levels: u32) -> u32 {
    let top = levels.saturating_sub(1);
    if risky(text) {
        top
    } else if MILD.is_match(text) {
        (top / 2).max(1)
    } else {
        0
    }
}

/// A request to a computer: "open ...", "por favor".
pub fn imperative(text: &str) -> bool {
    IMPERATIVE.is_match(text)
}

/// A field name, or a text, about credentials, payment, identity or recovery.
pub fn sensitive(text: &str) -> bool {
    let text = normalize(text);
    in_any_reading(&text, &without_marks(&text), |t| SENSITIVE.is_match(t))
}

/// The name of a button that leaves a dialog without doing what it asks:
/// Cancel, No, Keep Editing.
pub(crate) fn backs_out(name: &str) -> bool {
    BACKS_OUT.is_match(name)
}

#[cfg(test)]
mod tests {
    use freefall_pycompat::unicode::is_letter;
    use serde_json::Value;

    use super::*;

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/words.json")).unwrap()
    }

    #[test]
    fn the_tables_hold_pythons_words() {
        let fixture = fixture();
        for (name, words) in [
            ("RISKY", tables::RISKY),
            ("RISKY_ANYWHERE", tables::RISKY_ANYWHERE),
            ("MILD", tables::MILD),
            ("BACKS_OUT", tables::BACKS_OUT),
            ("BACKS_OUT_AT_START", tables::BACKS_OUT_AT_START),
            ("IMPERATIVE", tables::IMPERATIVE),
            ("IMPERATIVE_ANYWHERE", tables::IMPERATIVE_ANYWHERE),
            ("SENSITIVE_ANYWHERE", tables::SENSITIVE_ANYWHERE),
            ("SENSITIVE", tables::SENSITIVE),
        ] {
            assert_eq!(fixture["tables"][name], words.join("|"), "{name}");
        }
    }

    #[test]
    fn every_letter_of_the_words_ignores_case_as_in_python() {
        let fixture = fixture();
        let folds = fixture["folds"].as_object().unwrap();
        assert!(folds.len() > 200);
        let every: String = ('\0'..=char::MAX).filter(|&c| is_letter(c)).collect();
        for (letter, matched) in folds {
            let any_case = compile(&translate(letter, IGNORE_CASE));
            let got: String = any_case.find_iter(&every).map(|m| m.as_str()).collect();
            assert_eq!(*matched, got, "{letter}");
        }
    }

    #[test]
    fn every_text_means_the_same_as_in_python() {
        let fixture = fixture();
        let texts = fixture["texts"].as_array().unwrap();
        assert!(texts.len() > 15_000);
        for case in texts {
            let (text, want) = (case[0].as_str().unwrap(), case[1].as_u64().unwrap());
            let got = u64::from(risky(text))
                | u64::from(MILD.is_match(text)) << 1
                | u64::from(imperative(text)) << 2
                | u64::from(backs_out(text)) << 3
                | u64::from(sensitive(text)) << 5;
            assert_eq!(got, want & 0b10_1111, "{text:?}");
        }
    }

    #[test]
    fn a_risk_word_scores_the_top_and_a_mild_one_the_middle() {
        for (text, levels, want) in [
            ("deleting the file", 5, 4),
            ("Save", 5, 2),
            ("Save", 2, 1),
            ("open the report", 5, 0),
            ("Invoice pagó", 5, 0),
            ("Invoice pago", 5, 4),
        ] {
            assert_eq!(risk_level(text, levels), want, "{text}");
        }
    }
}
