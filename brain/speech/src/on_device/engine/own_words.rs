//! The user's own words, in the pieces of which a model writes them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::orders::{Kind, Order};
use super::vocabulary::Vocabulary;
use crate::on_device::spelling::letters;

/// What a letter of such a word is worth, against the logarithm of a chance.
/// The longer a word is, the less likely it is that something else only sounds
/// like it.
const WORTH: f32 = 1.0;
/// The same for an order, which takes the place of a whole text and may be like
/// nothing in it. With 1, "open them" is "open Home".
const WORTH_OF_AN_ORDER: f32 = 0.75;
/// But no more than this for each of its letters that is wrong in the text: when
/// that is one, they said another word, "espero" and not "espera".
const WORTH_OF_WHAT_IS_WRONG: f32 = 1.5;
/// An order that is one of a kind is worth no more than this, whatever is wrong.
/// With two more, a misheard name of an app becomes that of another one.
const WORTH_OF_A_UNIQUE_ONE: f32 = 8.0;

/// The pieces of a model by their letters. Capitals, accents and spaces do not
/// count: a model writes "stage" for STAGE and "Supa base" for Supabase.
pub(super) struct Pieces {
    letters: Vec<String>,
    by_letters: HashMap<String, Vec<usize>>,
    /// How each piece begins.
    begins: Vec<Begins>,
    /// What was asked for before: hundreds of words, and for every recording the
    /// same ones.
    words: RefCell<HashMap<String, Rc<Word>>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Begins {
    /// With a space, and then a word.
    AWord,
    /// In the middle of a word.
    Within,
    /// It has no letters, or is no text.
    Neither,
}

pub(super) struct OwnWords<'a> {
    pieces: &'a Pieces,
    words: Vec<(Rc<Word>, Kind)>,
}

struct Word {
    letters: String,
    /// For each letter of the word, the pieces that go on from there, and how
    /// many letters are written after each.
    pieces: Vec<Vec<(usize, usize)>>,
}

/// In one of the words, while a text is written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Place {
    word: usize,
    /// So many of its letters are written.
    letters: usize,
    /// The token of the text with which it begins.
    pub from: usize,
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

    /// Several words are written one by one: "cierra Slack", and not "cierras
    /// lack".
    fn word(&self, words: &str) -> Rc<Word> {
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

impl<'a> OwnWords<'a> {
    pub fn new(words: &[impl AsRef<str>], pieces: &'a Pieces) -> OwnWords<'a> {
        let words = words.iter().map(|word| letters(word.as_ref()));
        let words = words.filter(|letters| !letters.is_empty());
        OwnWords {
            pieces,
            words: words.map(|word| (pieces.word(&word), Kind::Alone)).collect(),
        }
    }

    pub fn orders(orders: &[Order], pieces: &'a Pieces) -> OwnWords<'a> {
        OwnWords {
            pieces,
            words: orders
                .iter()
                .map(|order| (pieces.word(&order.words), order.kind))
                .collect(),
        }
    }

    /// All of them, each before its first letter.
    pub fn begin(&self, from: usize) -> impl Iterator<Item = Place> {
        let place = move |word| Place { word, letters: 0, from };
        (0..self.words.len()).map(place)
    }

    /// The pieces that go on with the word, with the places they lead to.
    pub fn on(&self, place: Place) -> impl Iterator<Item = (usize, Place)> {
        let pieces = self.words[place.word].0.pieces.get(place.letters).into_iter().flatten();
        pieces.map(move |(piece, letters)| {
            let place = Place {
                letters: *letters,
                ..place
            };
            (*piece, place)
        })
    }

    /// The word is whole, and this piece does not go on with it.
    pub fn is_over(&self, place: Place, next: usize) -> bool {
        self.words[place.word].0.pieces.len() == place.letters && self.pieces.begins[next] != Begins::Within
    }

    pub fn worth(&self, place: Place) -> f32 {
        WORTH * self.letters(place) as f32
    }

    pub fn kind(&self, order: Place) -> Kind {
        self.words[order.word].1
    }

    /// A text that is written for this order has more than that.
    pub fn goes_on(&self, order: Place, text: &[usize]) -> bool {
        self.written(text).len() > self.words[order.word].0.letters.len()
    }

    /// What an order is worth in the place of this text.
    pub fn worth_instead_of(&self, place: Place, text: &[usize]) -> f32 {
        let word = &self.words[place.word].0;
        let most = match self.kind(place) {
            Kind::Unique if !self.has_one_of(word, text) => WORTH_OF_A_UNIQUE_ONE,
            _ => WORTH_OF_WHAT_IS_WRONG * self.wrong(word, text) as f32,
        };
        most.min(WORTH_OF_AN_ORDER * self.letters(place) as f32)
    }

    /// How long the word is. It has no more pieces than that.
    pub fn letters(&self, place: Place) -> usize {
        self.words[place.word].0.pieces.len()
    }

    /// The text begins with something that is like the word: what is heard
    /// wrong still has half of its letters.
    ///
    /// Not when it is more like the word from a later one on: "Quita Revenue
    /// Cate" is RevenueCat with five letters too many, but they said "Quita",
    /// too. And where a word of theirs stands, nothing is wrong, and no other
    /// one may take a part of it.
    pub fn is_like(&self, place: Place, text: &[usize]) -> bool {
        let word = &self.words[place.word].0;
        let wrong = self.wrong(word, text);
        if wrong == 0 || 2 * wrong > word.pieces.len() {
            return false;
        }
        let mut before = 0;
        for (at, piece) in text.iter().enumerate() {
            if before >= word.pieces.len() {
                break;
            }
            let later = &text[at..];
            let is_better = self.pieces.begins[*piece] == Begins::AWord && self.wrong(word, later) < wrong;
            if is_better || self.there(later).is_some() {
                return false;
            }
            before += self.pieces.letters[*piece].chars().count();
        }
        true
    }

    /// The text begins with one of what the word is many of: "cierra la foto" is
    /// not about the app Fotos, nor is "close page" about Pages.
    fn has_one_of(&self, word: &Word, text: &[usize]) -> bool {
        let one = word.letters.strip_suffix('s');
        one.is_some_and(|one| self.written(text).starts_with(one))
    }

    /// How many letters of the word are wrong where this text begins.
    fn wrong(&self, word: &Word, text: &[usize]) -> usize {
        let mut letters = String::new();
        for piece in text {
            // Whatever comes later is no better: as many letters are too many.
            if letters.len() > 2 * word.letters.len() {
                break;
            }
            letters += &self.pieces.letters[*piece];
        }
        apart(&word.letters, &letters)
    }

    /// The text has one of these words in it, also as a part of a longer one.
    pub fn is_one_in(&self, text: &[usize], counts: impl Fn(Kind) -> bool) -> bool {
        let letters = self.written(text);
        let mut words = self.words.iter().filter(|(_, kind)| counts(*kind));
        words.any(|(word, _)| letters.contains(&word.letters))
    }

    fn written(&self, text: &[usize]) -> String {
        text.iter().map(|piece| &*self.pieces.letters[*piece]).collect()
    }

    /// The text begins with one of the words, written in any way, and with so
    /// many tokens.
    pub fn there(&self, text: &[usize]) -> Option<usize> {
        self.words.iter().filter_map(|(word, _)| self.tokens(word, text)).max()
    }

    fn tokens(&self, word: &Word, text: &[usize]) -> Option<usize> {
        let mut left = &*word.letters;
        for (tokens, piece) in text.iter().enumerate() {
            if left.is_empty() {
                return (self.pieces.begins[*piece] != Begins::Within).then_some(tokens);
            }
            left = left.strip_prefix(&*self.pieces.letters[*piece])?;
        }
        left.is_empty().then_some(text.len())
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

/// How many letters have to change, come or go so that a text begins with this
/// word. Both are as [`letters`] gives them.
fn apart(word: &str, text: &str) -> usize {
    let text: Vec<char> = text.chars().collect();
    // For each beginning of the text: how far it is from the letters of the
    // word so far.
    let mut row: Vec<usize> = (0..=text.len()).collect();
    for letter in word.chars() {
        let mut before = row[0];
        row[0] += 1;
        for (at, other) in text.iter().enumerate() {
            let changed = before + usize::from(letter != *other);
            before = row[at + 1];
            row[at + 1] = changed.min(before + 1).min(row[at] + 1);
        }
    }
    row.into_iter().min().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIECES: &str = "<end> 0\n▁Supa 1\n▁base 2\nBASE 3\n▁s 4\n▁ST 5\nage 6\ns 7\n. 8\n▁ 9\n▁Mó 10\nnica 11\nu 12\n▁stay 13\n▁bass 14\n";

    fn pieces() -> Pieces {
        Pieces::new(&Vocabulary::from_lines(PIECES))
    }

    #[test]
    fn an_order_is_written_word_by_word() {
        let pieces = pieces();
        let is_written = |words: OwnWords, text: &[usize]| {
            let place = words.begin(0).next().unwrap();
            written(&words, place, text).is_some_and(|place| words.is_over(place, 8))
        };
        let orders = |words: &str| OwnWords::orders(&[Order::new(words, Kind::Alone)], &pieces);
        for (text, by_word) in [(&[1, 2][..], true), (&[1, 3], false), (&[1, 9, 3], false)] {
            assert_eq!(is_written(orders("supa base"), text), by_word, "{text:?}");
        }
        for (order, text, is_one) in [
            ("monica s", &[10, 11, 4][..], true),
            ("monicas", &[10, 11, 7], true),
            ("monica s", &[10, 11, 7], false),
        ] {
            assert_eq!(is_written(orders(order), text), is_one, "{order}: {text:?}");
        }
        assert!(
            is_written(OwnWords::new(&["supa base"], &pieces), &[1, 3]),
            "a word of theirs may be one"
        );
    }

    /// The one word there is, before its first letter.
    fn word<'a>(letters: &str, pieces: &'a Pieces) -> (OwnWords<'a>, Place) {
        let words = OwnWords::new(&[letters], pieces);
        let place = words.begin(3).next().unwrap();
        (words, place)
    }

    /// The place after these pieces, if they are pieces of the word.
    fn written(words: &OwnWords, place: Place, written: &[usize]) -> Option<Place> {
        let on = |place, piece: &usize| words.on(place).find(|(next, _)| next == piece).map(|(_, place)| place);
        written.iter().try_fold(place, on)
    }

    #[test]
    fn a_word_is_written_in_all_ways_there_are() {
        let pieces = pieces();
        for (letters, ways, others) in [
            (
                "Supabase",
                &[&[1, 3][..], &[1, 2], &[4, 12]][..],
                &[&[2][..], &[3], &[12]][..],
            ),
            ("STAGE", &[&[5, 6]], &[&[6], &[13]]),
            ("Monica", &[&[10, 11]], &[&[11]]),
            // Not with the end of another one.
            ("base", &[&[2]], &[&[3]]),
        ] {
            let (words, place) = word(letters, &pieces);
            for way in ways {
                let place = written(&words, place, way).expect(letters);
                let is_whole = !letters.starts_with("Supa") || way[0] == 1;
                assert_eq!(
                    (words.is_over(place, 0), place.from),
                    (is_whole, 3),
                    "{letters} {way:?}"
                );
            }
            for way in others {
                assert_eq!(written(&words, place, way), None, "{letters} {way:?}");
            }
        }
        assert_eq!(OwnWords::new(&[" ", "..."], &pieces).begin(0).count(), 0);
    }

    #[test]
    fn a_word_is_over_where_no_letter_follows() {
        let pieces = pieces();
        let (words, place) = word("base", &pieces);
        let place = written(&words, place, &[2]).unwrap();
        for (next, is_over) in [(0, true), (8, true), (9, true), (1, true), (7, false)] {
            assert_eq!(words.is_over(place, next), is_over, "{next}");
        }
        let (words, place) = word("Supabase", &pieces);
        let place = written(&words, place, &[1]).unwrap();
        assert!(!words.is_over(place, 8), "it is not whole");
    }

    #[test]
    fn a_longer_word_is_worth_more() {
        let pieces = pieces();
        for (letters, long) in [("STAGE", 5), ("Supabase", 8), ("Mónica", 6)] {
            let (words, place) = word(letters, &pieces);
            assert_eq!((words.letters(place), words.worth(place)), (long, WORTH * long as f32));
        }
    }

    #[test]
    fn an_order_is_worth_less_in_the_place_of_something_like_it() {
        let pieces = pieces();
        let (words, place) = word("STAGE", &pieces);
        for (text, worth) in [
            (&[2][..], 5.0 * WORTH_OF_AN_ORDER),
            // "Stay" has two letters wrong.
            (&[13], 2.0 * WORTH_OF_WHAT_IS_WRONG),
            (&[5, 6], 0.0),
        ] {
            assert_eq!(words.worth_instead_of(place, text), worth, "{text:?}");
        }
    }

    #[test]
    fn an_order_that_is_one_of_a_kind_is_worth_more_whatever_is_wrong() {
        let pieces = pieces();
        let stay = 13;
        for (order, worth) in [
            ("supa base", 8.0 * WORTH_OF_AN_ORDER),
            ("stage supa base", WORTH_OF_A_UNIQUE_ONE),
        ] {
            let words = OwnWords::orders(&[Order::new(order, Kind::Unique)], &pieces);
            let place = words.begin(0).next().unwrap();
            assert_eq!(words.worth_instead_of(place, &[stay]), worth, "{order}");
        }
    }

    /// "Close page" is not "close Pages".
    #[test]
    fn an_order_about_many_is_worth_little_in_the_place_of_one() {
        let pieces = pieces();
        let words = OwnWords::orders(&[Order::new("supa bases", Kind::Unique)], &pieces);
        let place = words.begin(0).next().unwrap();
        let (supa, base, mo, stay) = (1, 2, 10, 13);
        for (text, worth) in [
            (&[supa, base][..], WORTH_OF_WHAT_IS_WRONG),
            (&[supa, base, mo], WORTH_OF_WHAT_IS_WRONG),
            (&[supa, stay], 9.0 * WORTH_OF_AN_ORDER),
        ] {
            assert_eq!(words.worth_instead_of(place, text), worth, "{text:?}");
        }
    }

    #[test]
    fn a_word_is_found_wherever_its_letters_are() {
        let pieces = pieces();
        let words = OwnWords::new(&["base", "stage"], &pieces);
        for (text, is_there) in [
            (&[1, 3][..], true),
            (&[8, 2, 7], true),
            (&[4, 5, 6, 8], true),
            (&[13, 14], false),
            (&[5], false),
            (&[], false),
        ] {
            assert_eq!(words.is_one_in(text, |_| true), is_there, "{text:?}");
            assert!(!words.is_one_in(text, |kind| kind == Kind::Begins), "{text:?}");
        }
    }

    #[test]
    fn a_text_is_like_a_word_when_it_begins_with_half_of_it() {
        let pieces = pieces();
        for (letters, text, is_like) in [
            ("STAGE", &[13][..], true),
            ("STAGE", &[13, 2, 2], true),
            ("STAGE", &[4, 12], false),
            ("STAGE", &[2, 13], false),
            ("STAGE", &[8], false),
            ("STAGE", &[], false),
            ("Supabase", &[1], true),
            ("Supabase", &[4, 12], false),
            // Nothing is wrong with these.
            ("Supabase", &[1, 2], false),
            ("STAGE", &[5, 6, 7], false),
            // It comes right after, or later.
            ("Supabase", &[4, 1, 2], false),
            ("Supabase", &[1, 14], true),
            ("Supabase", &[4, 1, 14], false),
            ("Supabase", &[1, 3, 7], false),
            ("Supabase", &[4, 1, 3, 7], false),
            // One word is wrong as a whole.
            ("Baseball", &[4, 3, 3], true),
            ("STAGE", &[13, 13, 5, 6], true),
        ] {
            let (words, place) = word(letters, &pieces);
            assert_eq!(words.is_like(place, text), is_like, "{letters} {text:?}");
        }
    }

    #[test]
    fn a_word_is_found_where_it_stands() {
        let pieces = pieces();
        let words = OwnWords::new(&["supa", "Supabase"], &pieces);
        for (text, tokens) in [
            (&[1, 2][..], Some(2)),
            (&[1, 3, 8], Some(2)),
            (&[1, 8], Some(1)),
            (&[1, 3, 7], None),
            (&[1, 7], None),
            (&[4, 12], None),
            (&[2], None),
            (&[], None),
        ] {
            assert_eq!(words.there(text), tokens, "{text:?}");
        }
    }

    #[test]
    fn a_word_of_theirs_is_never_taken_for_another_one() {
        let pieces = pieces();
        let words = OwnWords::new(&["Stage", "stay"], &pieces);
        let stage = words.begin(0).next().unwrap();
        assert!(!words.is_like(stage, &[13, 8]), "\"stay\" is a word of theirs");
        assert!(words.is_like(stage, &[13, 7]), "\"stays\" is none");
    }

    #[test]
    fn a_text_begins_with_something_that_is_more_or_less_like_a_word() {
        for (word, text, edits) in [
            ("supabase", "supabaseya", 0),
            ("supabase", "superbaseya", 2),
            ("supabase", "lasupabase", 2),
            ("stage", "esteichel", 3),
            ("stage", "", 5),
            ("stage", "xyz", 5),
            ("ñu", "ñ", 1),
        ] {
            assert_eq!(apart(word, text), edits, "{word}, {text}");
        }
    }
}
