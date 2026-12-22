//! What was said, in words and parts.

use freefall_text::text::lower;
use freefall_text::unicode::without_marks;

use crate::words::split_first;

/// Another word without its accent: "sí" and "si", "está" and "esta". A
/// question begins with one, too.
const ACCENTED: [&str; 18] = [
    "sí", "está", "sé", "mí", "tú", "él", "té", "dé", "qué", "cómo", "cuándo", "dónde", "quién", "cuál", "cuánto",
    "cuánta", "cuántos", "cuántas",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd)]
pub enum Ends {
    Nothing,
    /// With a comma, a colon or a dash.
    Part,
    Sentence,
}

#[derive(Debug)]
pub struct Word<'a> {
    /// Without the marks around it.
    pub bare: &'a str,
    /// In small letters, and without accents where they say nothing.
    pub key: String,
    /// Where it begins, with the marks before it.
    pub at: usize,
    pub ends: Ends,
    /// "¿Qué" and "¡hola".
    pub opens: bool,
    /// "tal?"
    pub asks: bool,
}

pub fn words(said: &str) -> Vec<Word<'_>> {
    let mut words: Vec<Word> = vec![];
    let mut rest = said;
    while !rest.is_empty() {
        let at = said.len() - rest.len();
        let (word, after) = split_first(rest);
        rest = after;
        // "-la" is an option of a command, and a hyphen alone is a dash.
        let is_mark = |c: char| !c.is_alphanumeric();
        let bare = word
            .trim_start_matches(|c| is_mark(c) && c != '-')
            .trim_end_matches(is_mark);
        // A dash.
        if bare.is_empty() {
            if let Some(last) = words.last_mut().filter(|last| last.ends == Ends::Nothing) {
                last.ends = Ends::Part;
            }
            continue;
        }
        let marks = &word[word.rfind(bare).map_or(0, |at| at + bare.len())..];
        let ends = match () {
            () if marks.contains(['.', '…', '!', '?']) => Ends::Sentence,
            () if marks.contains([',', ';', ':']) => Ends::Part,
            () => Ends::Nothing,
        };
        words.push(Word {
            bare,
            key: key(bare),
            at,
            ends,
            opens: word.starts_with(['¿', '¡']),
            asks: marks.contains('?'),
        });
    }
    words
}

fn key(word: &str) -> String {
    let low = lower(word);
    match ACCENTED.contains(&low.as_str()) {
        true => low,
        false => without_marks(&low),
    }
}

/// From mark to mark.
pub fn parts<'w, 'a>(words: &'w [Word<'a>]) -> Vec<&'w [Word<'a>]> {
    words.split_inclusive(|word| word.ends != Ends::Nothing).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_not_of_a_word_but_say_where_a_part_ends() {
        let said = "Hola, ¿qué tal? Sí — it's 3:30 en ana@example.com.";
        let words = words(said);
        let keys: Vec<&str> = words.iter().map(|word| word.key.as_str()).collect();
        assert_eq!(
            keys,
            ["hola", "qué", "tal", "sí", "it's", "3:30", "en", "ana@example.com"]
        );
        let lengths: Vec<usize> = parts(&words).iter().map(|part| part.len()).collect();
        assert_eq!(lengths, [1, 2, 1, 4]);
        assert!(words[1].opens && words[2].asks && words[2].ends == Ends::Sentence);
        assert_eq!(&said[words[1].at..words[2].at], "¿qué ");
        assert_eq!((words[0].bare, words[0].ends), ("Hola", Ends::Part));
    }

    #[test]
    fn only_some_accents_say_something() {
        let keys = |said| words(said).iter().map(|word| word.key.clone()).collect::<Vec<_>>();
        assert_eq!(keys("Mañana está aquí"), ["manana", "está", "aqui"]);
        assert!(words("").is_empty() && words(" … ").is_empty());
    }
}
