//! The pieces of which a model writes its texts, and how it writes a word in them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::orders::Kind;
use super::vocabulary::Vocabulary;
use crate::on_device::spelling::letters;

/// The pieces of a model by their letters. Capitals, accents and spaces do not
/// count: a model writes "stage" for STAGE and "Supa base" for Supabase.
pub(super) struct Pieces {
    letters: Vec<String>,
    by_letters: HashMap<String, Vec<usize>>,
    /// With their capitals, accents and spaces.
    by_text: HashMap<String, usize>,
    begins: Vec<Begins>,
    /// What was asked for before: hundreds of words, and for every recording the
    /// same ones.
    words: RefCell<HashMap<(String, Kind), Rc<Word>>>,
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

/// A word in the pieces of a model. Or some that are written one by one: "cierra
/// Slack", and not "cierras lack".
pub(super) struct Word {
    pub letters: String,
    /// For each letter of the word, the pieces that go on from there, and how
    /// many letters are written after each.
    pub ways: Vec<Vec<(usize, usize)>>,
    /// How a model writes it: one that knows the name, and one that does not. Only
    /// an order about an app has that.
    pub as_written: Vec<Vec<usize>>,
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
            by_text: vocabulary.pieces().map(String::from).zip(0..).collect(),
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

    /// There are hundreds of orders about apps, so each is only looked for as models
    /// write it.
    pub fn word(&self, words: &str, kind: Kind) -> Rc<Word> {
        let mut known = self.words.borrow_mut();
        let word = known.entry((words.to_owned(), kind)).or_insert_with(|| {
            Rc::new(match kind {
                Kind::App => Word::as_models_write(words, self),
                Kind::Alone | Kind::Unique | Kind::Begins | Kind::Unexpected => Word::in_all_ways(words, self),
            })
        });
        word.clone()
    }

    /// The pieces in which a model writes this text: it learned from texts in
    /// which, over and over, the two neighbours were joined whose joint piece
    /// comes first in its list.
    fn of(&self, text: &str) -> Vec<usize> {
        let mut pieces = vec![];
        for word in text.split(' ') {
            let mut parts: Vec<String> = format!(" {word}").chars().map(String::from).collect();
            let first = |parts: &[String]| {
                let joints = parts.windows(2).map(<[String]>::concat).enumerate();
                let pieces = joints.filter_map(|(at, joint)| Some((*self.by_text.get(&joint)?, at, joint)));
                pieces.min()
            };
            while let Some((_, at, joint)) = first(&parts) {
                parts.splice(at..at + 2, [joint]);
            }
            pieces.extend(parts.iter().filter_map(|part| self.by_text.get(part)));
        }
        pieces
    }
}

impl Word {
    /// No piece goes on from one of these words into the next, and each begins
    /// with a space.
    fn in_all_ways(words: &str, pieces: &Pieces) -> Word {
        let mut ways: Vec<Vec<(usize, usize)>> = vec![];
        for part in words.split(' ').map(letters) {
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
            letters: letters(words),
            ways,
            as_written: vec![],
        }
    }

    /// With a name in it: as that is written, in small letters, or with a capital
    /// at each word.
    fn as_models_write(words: &str, pieces: &Pieces) -> Word {
        let small = words.to_lowercase();
        let each: Vec<String> = small.split(' ').map(with_a_capital).collect();
        let as_written = [words, &small].map(|text| pieces.of(&with_a_capital(text)));
        let others = [each.join(" "), small].map(|text| pieces.of(&text));
        let mut ways = vec![vec![]; letters(words).chars().count()];
        for written in as_written.iter().chain(&others) {
            let mut at = 0;
            for piece in written {
                let on = (*piece, at + pieces.letters[*piece].chars().count());
                // What is no letter may still come after the last one: "Options+".
                if let Some(ways) = ways.get_mut(at)
                    && !ways.contains(&on)
                {
                    ways.push(on);
                }
                at = on.1;
            }
        }
        Word {
            letters: letters(words),
            ways,
            as_written: as_written.into(),
        }
    }
}

fn with_a_capital(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The word is whole after these pieces.
    fn is_written(word: &Word, text: &[usize]) -> bool {
        let on = |at: usize, piece: &usize| {
            let mut ways = word.ways.get(at)?.iter();
            ways.find(|(next, _)| next == piece).map(|(_, letters)| *letters)
        };
        text.iter().try_fold(0, on) == Some(word.ways.len())
    }

    #[test]
    fn an_order_is_written_word_by_word() {
        let list = "<end> 0\n▁Supa 1\n▁base 2\nBASE 3\n▁ 4\n▁Mó 5\nnica 6\n▁s 7\ns 8\n";
        let pieces = Pieces::new(&Vocabulary::from_lines(list));
        for (order, text, is_one) in [
            ("supa base", &[1, 2][..], true),
            ("supa base", &[1, 3], false),
            ("supa base", &[1, 4, 3], false),
            ("monica s", &[5, 6, 7], true),
            ("monica s", &[5, 6, 8], false),
            ("monicas", &[5, 6, 8], true),
        ] {
            let word = pieces.word(order, Kind::Alone);
            assert_eq!(is_written(&word, text), is_one, "{order}: {text:?}");
        }
    }

    const JOINED: &str = "A 0\n▁a 1\nbr 2\nab 3\n▁A 4\n▁Ab 5\nre 6\nbre 7\n▁ 8\nA 9\nb 10\nr 11\ne 12\na 13\n";

    #[test]
    fn a_model_joins_what_comes_first_in_its_list() {
        let pieces = Pieces::new(&Vocabulary::from_lines(JOINED));
        for (text, written) in [
            // "br" comes before "▁A" and "re", and then there is "bre".
            ("Abre", &[4, 7][..]),
            ("Ab", &[5]),
            ("abra", &[1, 2, 13]),
            // The first "A" is a byte.
            ("rA", &[8, 11, 9]),
            ("a b", &[1, 8, 10]),
            ("r中", &[8, 11]),
        ] {
            assert_eq!(pieces.of(text), written, "{text}");
        }
    }

    #[test]
    fn an_order_about_an_app_is_looked_for_as_models_write_it() {
        let pieces = Pieces::new(&Vocabulary::from_lines(JOINED));
        let word = |kind| pieces.word("abre Ab", kind);
        // "Abre Ab", "Abre ab", "abre ab", "abre Ab".
        for text in [&[4, 7, 5][..], &[4, 7, 1, 10], &[1, 7, 1, 10], &[1, 7, 5]] {
            assert!(is_written(&word(Kind::App), text), "{text:?}");
        }
        let in_other_pieces = &[5, 6, 5];
        assert!(!is_written(&word(Kind::App), in_other_pieces));
        assert!(is_written(&word(Kind::Alone), in_other_pieces));
        assert_eq!(word(Kind::App).as_written, [pieces.of("Abre Ab"), pieces.of("Abre ab")]);
    }
}
