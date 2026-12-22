//! Which letters belong to a script the word lists cover.
//!
//! The ranges were made from the names of the characters in Unicode 15.1, the
//! version of `freefall_text`: do not edit them by hand. What is no letter may
//! fall inside a range.

use Script::{Cyrillic, Latin, Other};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Script {
    Latin,
    Cyrillic,
    /// Arabic, Devanagari, Chinese, Japanese or Korean.
    Other,
}

/// The script of a letter, or `None` when the word lists do not cover it
/// (Greek, Thai, Hebrew ...).
pub(crate) fn script(letter: char) -> Option<Script> {
    let after = RANGES.partition_point(|&(first, ..)| first <= letter);
    let &(_, last, script) = RANGES.get(after.checked_sub(1)?)?;
    (letter <= last).then_some(script)
}

#[rustfmt::skip]
const RANGES: &[(char, char, Script)] = &[
    ('\u{41}', '\u{7a}', Latin),
    ('\u{c0}', '\u{2af}', Latin),
    ('\u{400}', '\u{52f}', Cyrillic),
    ('\u{620}', '\u{6ff}', Other),
    ('\u{750}', '\u{77f}', Other),
    ('\u{870}', '\u{97f}', Other),
    ('\u{1100}', '\u{11ff}', Other),
    ('\u{1c80}', '\u{1c88}', Cyrillic),
    ('\u{1d00}', '\u{1d25}', Latin),
    ('\u{1d2b}', '\u{1d2b}', Cyrillic),
    ('\u{1d62}', '\u{1d65}', Latin),
    ('\u{1d6b}', '\u{1d77}', Latin),
    ('\u{1d79}', '\u{1d9a}', Latin),
    ('\u{1e00}', '\u{1eff}', Latin),
    ('\u{2090}', '\u{209c}', Latin),
    ('\u{2184}', '\u{2184}', Latin),
    ('\u{2c60}', '\u{2c7c}', Latin),
    ('\u{2c7e}', '\u{2c7f}', Latin),
    ('\u{3041}', '\u{30ff}', Other),
    ('\u{3131}', '\u{318e}', Other),
    ('\u{31f0}', '\u{9fff}', Other),
    ('\u{a640}', '\u{a69b}', Cyrillic),
    ('\u{a722}', '\u{a76f}', Latin),
    ('\u{a771}', '\u{a787}', Latin),
    ('\u{a78b}', '\u{a7d9}', Latin),
    ('\u{a7f5}', '\u{a7f7}', Latin),
    ('\u{a7fa}', '\u{a7ff}', Latin),
    ('\u{a8f2}', '\u{a8fe}', Other),
    ('\u{a960}', '\u{a97c}', Other),
    ('\u{ab30}', '\u{ab5a}', Latin),
    ('\u{ab60}', '\u{ab64}', Latin),
    ('\u{ab66}', '\u{ab68}', Latin),
    ('\u{ac00}', '\u{fad9}', Other),
    ('\u{fb00}', '\u{fb06}', Latin),
    ('\u{fb50}', '\u{fefc}', Other),
    ('\u{1aff0}', '\u{1b001}', Other),
    ('\u{1b11f}', '\u{1b167}', Other),
    ('\u{1df00}', '\u{1df2a}', Latin),
    ('\u{1e051}', '\u{1e06a}', Cyrillic),
    ('\u{1ee00}', '\u{323af}', Other),
];

#[cfg(test)]
mod tests {
    use freefall_text::unicode::is_letter;

    use super::*;

    #[test]
    fn every_letter_has_its_script() {
        let words = crate::testing::words();
        let mut letters = ('\0'..=char::MAX).filter(|&c| is_letter(c));
        for run in words["letters"].as_array().unwrap() {
            let [first, last] = [&run[0], &run[1]].map(|cp| cp.as_u64().unwrap() as u32);
            for cp in first..=last {
                let letter = letters.next().unwrap();
                let got = script(letter).map_or(String::new(), |s| format!("{s:?}"));
                assert_eq!((letter as u32, got.as_str()), (cp, run[2].as_str().unwrap()));
            }
        }
        assert_eq!(letters.next(), None);
    }
}
