//! Which name somebody means. They say it as they remember it, and a speech
//! model writes it as it hears it.

use std::iter;

use freefall_text::text::lower;
use freefall_text::unicode::without_marks;

/// The fewest letters with which a name may be a little wrong. A short one is
/// soon another.
const LONG: usize = 6;

/// How well a name fits, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fit {
    is_inexact: bool,
    share: Share,
}

/// How much of the name it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Share {
    Whole,
    Beginning,
    Part,
}

impl Fit {
    /// No other name can fit better.
    pub const BEST: Fit = Fit {
        is_inexact: false,
        share: Share::Whole,
    };
}

/// Only whole words count: Ana is not in "Analytics", nor in "semana".
pub fn fit(wanted: &str, name: &str) -> Option<Fit> {
    let (wanted, words) = (plain(wanted), words(name));
    if wanted.is_empty() {
        return None;
    }
    let is_long = wanted.chars().count() >= LONG;
    let mut fits = Vec::new();
    // As it stands on a narrow tab, cut off within a word.
    if is_long && is_cut_off(&wanted, &words.concat()) {
        fits.push(Fit {
            is_inexact: true,
            share: Share::Beginning,
        });
    }
    for from in 0..words.len() {
        let mut said = String::new();
        for (last, word) in words.iter().enumerate().skip(from) {
            said += word;
            if said.len() > wanted.len() + char::MAX.len_utf8() {
                break;
            }
            let is_exact = said == wanted;
            if is_exact || is_long && is_one_letter_off(&said, &wanted) {
                fits.push(Fit {
                    is_inexact: !is_exact,
                    share: match from {
                        0 if last + 1 == words.len() => Share::Whole,
                        0 => Share::Beginning,
                        _ => Share::Part,
                    },
                });
            }
        }
    }
    fits.into_iter().min()
}

/// The same for all ways to write a name: "✳ Free-fall" is "freefall".
pub fn plain(name: &str) -> String {
    words(name).concat()
}

/// Without case, accents and signs. A number is a word of its own, so that
/// "goal 216" is "goal216".
fn words(name: &str) -> Vec<String> {
    let letters: Vec<char> = without_marks(&lower(name)).chars().collect();
    let kind = |c: &char| (c.is_alphabetic(), c.is_numeric());
    let words = letters.chunk_by(|a, b| kind(a) == kind(b));
    let words = words.filter(|word| word[0].is_alphanumeric());
    words.map(|word| word.iter().collect()).collect()
}

fn is_cut_off(beginning: &str, name: &str) -> bool {
    let rest = name.strip_prefix(beginning);
    rest.is_some_and(|rest| rest.starts_with(char::is_alphabetic))
}

/// One letter is wrong, missing or too many. A digit never is: "goal 215" is
/// another than "goal 216".
fn is_one_letter_off(a: &str, b: &str) -> bool {
    let same = iter::zip(a.chars(), b.chars()).take_while(|(a, b)| a == b);
    let same: usize = same.map(|(letter, _)| letter.len_utf8()).sum();
    let (a, b) = (&a[same..], &b[same..]);
    let (after_a, after_b) = (without_a_letter(a), without_a_letter(b));
    after_a.is_some_and(|rest| rest == b || after_b == Some(rest)) || after_b == Some(a)
}

/// Without its first one.
fn without_a_letter(text: &str) -> Option<&str> {
    text.strip_prefix(char::is_alphabetic)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(wanted: &str, name: &str) -> &'static str {
        match fit(wanted, name) {
            None => "no",
            Some(Fit { is_inexact, share }) => match (is_inexact, share) {
                (false, Share::Whole) => "whole",
                (false, Share::Beginning) => "beginning",
                (false, Share::Part) => "part",
                (true, Share::Whole) => "nearly whole",
                (true, Share::Beginning) => "nearly a beginning",
                (true, Share::Part) => "nearly a part",
            },
        }
    }

    #[test]
    fn a_name_is_the_same_however_it_is_written() {
        for (wanted, name) in [
            ("Audio", "audio"),
            ("audio", "✳ Audio"),
            ("river bank", "riverbank"),
            ("riverbank", "✳ River-Bank"),
            ("Facturacion", "Facturación"),
            ("Año nuevo", "ano nuevo"),
            ("goal 216", "goal216"),
            ("goal216", "Goal #216"),
            ("Ana's notes", "ana’s notes"),
            ("會議", "會議"),
        ] {
            assert_eq!(told(wanted, name), "whole", "{wanted}: {name}");
        }
    }

    #[test]
    fn a_part_is_of_whole_words() {
        for (wanted, name, fits) in [
            ("audio", "✳ audio — claude — 120×40", "beginning"),
            ("claude", "✳ audio — claude — 120×40", "part"),
            ("audio claude", "✳ audio — claude — 120×40", "beginning"),
            ("Inbox", "Inbox (3) - ana@example.com", "beginning"),
            ("example", "Inbox (3) - ana@example.com", "part"),
            ("goal", "goal216", "beginning"),
            ("Ana", "Analytics", "no"),
            ("Ana", "Plan de la semana", "no"),
            ("claude audio", "audio claude", "no"),
            ("audio", "", "no"),
            ("", "audio", "no"),
            ("✳", "✳", "no"),
        ] {
            assert_eq!(told(wanted, name), fits, "{wanted}: {name}");
        }
    }

    #[test]
    fn one_letter_of_a_long_name_may_be_wrong() {
        for (wanted, name, fits) in [
            ("invoce", "invoice", "nearly whole"),
            ("invoices", "invoice", "nearly whole"),
            ("imvoice", "✳ Invoice", "nearly whole"),
            ("nvoice", "invoice", "nearly whole"),
            ("river bnk", "River bank | Maps", "nearly a beginning"),
            ("invoce", "Send the invoice", "nearly a part"),
            ("añuario", "Anuarios", "nearly whole"),
            // Two are, or it is short.
            ("invce", "invoice", "no"),
            ("ivoce", "invoice", "no"),
            ("audo", "audio", "no"),
            // A number says which.
            ("goal 215", "goal 216", "no"),
            ("goal 21", "goal 216", "no"),
            ("goals 216", "goal 216", "nearly whole"),
        ] {
            assert_eq!(told(wanted, name), fits, "{wanted}: {name}");
        }
    }

    #[test]
    fn a_long_name_may_be_cut_off() {
        for (wanted, name, fits) in [
            ("Quarterly rep…", "Quarterly report 2026", "nearly a beginning"),
            ("Quarterly report 20", "Quarterly report 2026", "no"),
            ("terly report", "Quarterly report 2026", "no"),
            ("Quart", "Quarterly report 2026", "no"),
        ] {
            assert_eq!(told(wanted, name), fits, "{wanted}: {name}");
        }
    }

    #[test]
    fn the_whole_name_comes_before_a_part_and_an_exact_one_before_all() {
        let mut names = [
            "the invoce of may",
            "invoce of may",
            "invoce",
            "the invoice of may",
            "invoice of may",
            "invoice",
        ];
        names.sort_by_key(|name| fit("invoice", name));
        let best = [
            "invoice",
            "invoice of may",
            "the invoice of may",
            "invoce",
            "invoce of may",
            "the invoce of may",
        ];
        assert_eq!(names, best);
        assert_eq!(fit("invoice", "✳ Invoice"), Some(Fit::BEST));
    }
}
