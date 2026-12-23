//! The pieces of which a model writes its texts, and how it writes a word in them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::vocabulary::Vocabulary;
use crate::on_device::spelling::letters;

/// The pieces of a model by their letters. Capitals, accents and spaces do not
/// count: a model writes "stage" for STAGE and "Supa base" for Supabase.
pub(super) struct Pieces {
    letters: Vec<String>,
    by_letters: HashMap<String, Vec<usize>>,
    begins: Vec<Begins>,
    /// What was asked for before: hundreds of words, and for every recording the
    /// same ones.
    words: RefCell<HashMap<String, Rc<Word>>>,
}

/// How a piece begins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Begins {
    /// With a space, and then a word.
    AWord,
    /// In the middle of a word.
    Within,
    /// It has no letters, or is no text.
    Neither,
}

/// A word in the pieces of a model.
pub(super) struct Word {
    pub letters: String,
    /// For each letter of the word, the pieces that go on from there, and how
    /// many letters are written after each.
    pub pieces: Vec<Vec<(usize, usize)>>,
}

impl Pieces {
    pub fn new(vocabulary: &Vocabulary) -> Pieces {
        let mut by_letters: HashMap<String, Vec<usize>> = HashMap::new();
        let mut begins = vec![];
        for (piece, text) in vocabulary.pieces().enumerate() {
            let word = text.strip_prefix(' ').unwrap_or(text);
            begins.push(match word.chars().next() {
                Some(first) if !first.is_alphanumeric() => Begins::Neither,
                None => Begins::Neither,
                _ if word.len() < text.len() => Begins::AWord,
                _ => Begins::Within,
            });
            if !word.is_empty() && word.chars().all(char::is_alphanumeric) {
                by_letters.entry(letters(word)).or_default().push(piece);
            }
        }
        Pieces {
            letters: vocabulary.pieces().map(letters).collect(),
            by_letters,
            begins,
            words: RefCell::default(),
        }
    }

    pub fn letters(&self, piece: usize) -> &str {
        &self.letters[piece]
    }

    pub fn begins(&self, piece: usize) -> Begins {
        self.begins[piece]
    }

    /// Several words are written one by one: "cierra Slack", and not "cierras
    /// lack".
    pub fn word(&self, words: &str) -> Rc<Word> {
        let mut known = self.words.borrow_mut();
        if let Some(word) = known.get(words) {
            return word.clone();
        }
        let parts: Vec<String> = words.split(' ').map(letters).collect();
        let word = Rc::new(Word::new(&parts, self));
        known.insert(words.into(), word.clone());
        word
    }
}

impl Word {
    /// No piece goes on from one of these parts into the next, and each begins
    /// with a space.
    fn new(parts: &[String], pieces: &Pieces) -> Word {
        let mut ways: Vec<Vec<(usize, usize)>> = vec![];
        for part in parts {
            let before = ways.len();
            let ends: Vec<usize> = part.char_indices().map(|(at, _)| at).chain([part.len()]).collect();
            let from = |at: usize| {
                let to = at + 1..ends.len();
                let found = to.flat_map(|to| {
                    let found = pieces.by_letters.get(&part[ends[at]..ends[to]]);
                    found.into_iter().flatten().map(move |piece| (*piece, before + to))
                });
                found
                    .filter(|(piece, _)| at > 0 || pieces.begins[*piece] == Begins::AWord)
                    .collect()
            };
            ways.extend((0..ends.len() - 1).map(from));
        }
        Word {
            letters: parts.concat(),
            pieces: ways,
        }
    }
}
