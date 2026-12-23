//! The user's own words and what people say alone: where they stand in a text,
//! and what they are worth there.

use std::rc::Rc;

use super::orders::{Kind, Order};
use super::pieces::{Begins, Pieces, Word};
use crate::on_device::spelling::letters;

/// What a letter of such a word is worth, against the logarithm of a chance.
/// The longer a word is, the less likely it is that something else only sounds
/// like it.
const WORTH: f32 = 1.0;
/// The same for an order, which takes the place of a whole text and may be like
/// nothing in it.
const WORTH_OF_AN_ORDER: f32 = 0.75;
/// But no more than this for each of its letters that is wrong in the text: when
/// that is one, they said another word, "espero" and not "espera".
const WORTH_OF_WHAT_IS_WRONG: f32 = 1.5;
/// An order that is one of a kind is worth this, whatever is wrong.
const WORTH_OF_A_UNIQUE_ONE: f32 = 7.0;
/// And this what the model does not expect at the beginning of one: with more,
/// "por la tarde" would be "pon la tarde".
const WORTH_OF_AN_UNEXPECTED_ONE: f32 = 4.5;
/// And one about an app, until it is known how rare that is: a model writes "close
/// notes" whenever it sounds like that, and "cierra Ghostty" never. So it is asked
/// how likely each is where [nobody says a word](super::unheard), and this much of
/// that counts,
const WORTH_OF_A_RARE_ONE: f32 = 0.7;
/// from here on,
const NOT_RARE: f32 = -26.0;
/// but no less than this, with which "open YouTube" goes before "open your tube",
const WORTH_AT_LEAST: f32 = 2.0;
/// and no more than this.
const WORTH_AT_MOST: f32 = 14.0;

pub(super) struct OwnWords<'a> {
    pieces: &'a Pieces,
    words: Vec<Expected>,
}

/// Somebody may say it.
struct Expected {
    word: Rc<Word>,
    kind: Kind,
    /// The logarithm of the chance of an order about an app where nobody says a
    /// word, once the model was asked.
    unheard: Option<f32>,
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

impl<'a> OwnWords<'a> {
    pub fn new(words: &[impl AsRef<str>], pieces: &'a Pieces) -> OwnWords<'a> {
        let words = words.iter().map(|word| letters(word.as_ref()));
        let words = words.filter(|letters| !letters.is_empty());
        let word = |letters: String| Expected {
            word: pieces.word(&letters, Kind::Alone),
            kind: Kind::Alone,
            unheard: None,
        };
        OwnWords {
            pieces,
            words: words.map(word).collect(),
        }
    }

    /// `unheard`: how likely the model is to write this where nobody says a word.
    pub fn orders(orders: &[Order], pieces: &'a Pieces, unheard: impl Fn(&[usize]) -> Option<f32>) -> OwnWords<'a> {
        let word = |order: &Order| {
            let word = pieces.word(&order.words, order.kind);
            let ways: Option<Vec<f32>> = word.as_written.iter().map(|written| unheard(written)).collect();
            Expected {
                word,
                kind: order.kind,
                unheard: ways.and_then(|ways| ways.into_iter().reduce(f32::max)),
            }
        };
        OwnWords {
            pieces,
            words: orders.iter().map(word).collect(),
        }
    }

    /// All of them, each before its first letter.
    pub fn begin(&self, from: usize) -> impl Iterator<Item = Place> {
        let place = move |word| Place { word, letters: 0, from };
        (0..self.words.len()).map(place)
    }

    /// The pieces that go on with the word, with the places they lead to.
    pub fn on(&self, place: Place) -> impl Iterator<Item = (usize, Place)> {
        let ways = self.word(place).ways.get(place.letters).into_iter().flatten();
        ways.map(move |(piece, letters)| {
            let place = Place {
                letters: *letters,
                ..place
            };
            (*piece, place)
        })
    }

    /// The word is whole, and this piece does not go on with it.
    pub fn is_over(&self, place: Place, next: usize) -> bool {
        self.letters(place) == place.letters && self.pieces.begins(next) != Begins::Within
    }

    pub fn worth(&self, place: Place) -> f32 {
        WORTH * self.letters(place) as f32
    }

    pub fn kind(&self, order: Place) -> Kind {
        self.words[order.word].kind
    }

    /// A text that is written for this order has more than that.
    pub fn goes_on(&self, order: Place, text: &[usize]) -> bool {
        self.written(text).len() > self.word(order).letters.len()
    }

    /// What an order is worth in the place of this text.
    pub fn worth_instead_of(&self, place: Place, text: &[usize]) -> f32 {
        let Expected { word, kind, unheard } = &self.words[place.word];
        match kind {
            Kind::Unexpected => WORTH_OF_AN_UNEXPECTED_ONE,
            Kind::Unique | Kind::App if !self.has_one_of(word, text) => {
                let worth =
                    |unheard: f32| (WORTH_OF_A_RARE_ONE * (NOT_RARE - unheard)).clamp(WORTH_AT_LEAST, WORTH_AT_MOST);
                unheard.map_or(WORTH_OF_A_UNIQUE_ONE, worth)
            }
            Kind::Alone | Kind::Begins | Kind::Unique | Kind::App => {
                let wrong = WORTH_OF_WHAT_IS_WRONG * self.wrong(word, text) as f32;
                wrong.min(WORTH_OF_AN_ORDER * self.letters(place) as f32)
            }
        }
    }

    /// The orders of which nobody knows yet how rare they are, though that counts:
    /// in each way that a model writes them.
    pub fn unknown(&self) -> impl Iterator<Item = &[usize]> {
        let unknown = self.words.iter().filter(|expected| expected.unheard.is_none());
        unknown.flat_map(|expected| expected.word.as_written.iter().map(|written| &**written))
    }

    /// How much of the word is written, from 0 to 1.
    pub fn share(&self, place: Place) -> f32 {
        place.letters as f32 / self.letters(place) as f32
    }

    /// How long the word is. It has no more pieces than that.
    pub fn letters(&self, place: Place) -> usize {
        self.word(place).ways.len()
    }

    fn word(&self, place: Place) -> &Word {
        &self.words[place.word].word
    }

    /// The text begins with something that is like the word: what is heard
    /// wrong still has half of its letters.
    ///
    /// Not when it is more like the word from a later one on: "Quita Revenue
    /// Cate" is RevenueCat with five letters too many, but they said "Quita",
    /// too. And where a word of theirs stands, nothing is wrong, and no other
    /// one may take a part of it.
    pub fn is_like(&self, place: Place, text: &[usize]) -> bool {
        let word = self.word(place);
        let wrong = self.wrong(word, text);
        if wrong == 0 || 2 * wrong > word.ways.len() {
            return false;
        }
        let mut before = 0;
        for (at, piece) in text.iter().enumerate() {
            if before >= word.ways.len() {
                break;
            }
            let later = &text[at..];
            let is_better = self.pieces.begins(*piece) == Begins::AWord && self.wrong(word, later) < wrong;
            if is_better || self.there(later).is_some() {
                return false;
            }
            before += self.pieces.letters(*piece).chars().count();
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
            letters += self.pieces.letters(*piece);
        }
        apart(&word.letters, &letters)
    }

    /// The text has one of these words in it, also as a part of a longer one.
    /// Of those that count, by their kind and whether they are all of it.
    pub fn is_one_in(&self, text: &[usize], counts: impl Fn(Kind, bool) -> bool) -> bool {
        let letters = self.written(text);
        let mut words = self.words.iter();
        words.any(|Expected { word, kind, .. }| {
            letters.contains(&word.letters) && counts(*kind, letters == word.letters)
        })
    }

    fn written(&self, text: &[usize]) -> String {
        text.iter().map(|piece| self.pieces.letters(*piece)).collect()
    }

    /// The text begins with one of the words, written in any way, and with so
    /// many tokens.
    pub fn there(&self, text: &[usize]) -> Option<usize> {
        let tokens = self
            .words
            .iter()
            .filter_map(|expected| self.tokens(&expected.word, text));
        tokens.max()
    }

    fn tokens(&self, word: &Word, text: &[usize]) -> Option<usize> {
        let mut left = &*word.letters;
        for (tokens, piece) in text.iter().enumerate() {
            if left.is_empty() {
                return (self.pieces.begins(*piece) != Begins::Within).then_some(tokens);
            }
            left = left.strip_prefix(self.pieces.letters(*piece))?;
        }
        left.is_empty().then_some(text.len())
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
    use std::slice;

    use super::super::vocabulary::Vocabulary;
    use super::*;

    const PIECES: &str = "<end> 0\n▁Supa 1\n▁base 2\nBASE 3\n▁s 4\n▁ST 5\nage 6\ns 7\n. 8\n▁ 9\n▁Mó 10\nnica 11\nu 12\n▁stay 13\n▁bass 14\n";

    fn pieces() -> Pieces {
        Pieces::new(&Vocabulary::from_lines(PIECES))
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
            ("supa base", &[&[1, 3]], &[]),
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

    /// "Close notes" is worth less than "cierra Ghostty".
    #[test]
    fn an_order_about_an_app_is_worth_what_it_is_rare() {
        let pieces = pieces();
        let order = Order::new("supa BASE", Kind::App);
        let ways = &pieces.word(&order.words, order.kind).as_written;
        for (as_called, in_small, worth) in [
            (None, None, WORTH_OF_A_UNIQUE_ONE),
            (Some(-90.0), None, WORTH_OF_A_UNIQUE_ONE),
            (Some(-20.0), Some(-90.0), WORTH_AT_LEAST),
            (Some(-90.0), Some(NOT_RARE), WORTH_AT_LEAST),
            (Some(-31.0), Some(-40.0), 3.5),
            (Some(-90.0), Some(-90.0), WORTH_AT_MOST),
        ] {
            let unheard = |text: &[usize]| if *text == ways[0] { as_called } else { in_small };
            let words = OwnWords::orders(slice::from_ref(&order), &pieces, unheard);
            let (place, stay) = (words.begin(0).next().unwrap(), 13);
            assert_eq!(
                words.worth_instead_of(place, &[stay]),
                worth,
                "{as_called:?}, {in_small:?}"
            );
            let is_known = as_called.is_some() && in_small.is_some();
            assert_eq!(words.unknown().count(), if is_known { 0 } else { 2 });
        }
    }

    #[test]
    fn only_of_an_order_about_an_app_it_counts_how_rare_it_is() {
        let pieces = pieces();
        let orders =
            [Kind::Unique, Kind::Alone, Kind::Begins, Kind::Unexpected].map(|kind| Order::new("supa base", kind));
        let words = OwnWords::orders(&orders, &pieces, |_| Some(-90.0));
        assert_eq!(words.unknown().count(), 0);
        let (place, stay) = (words.begin(0).next().unwrap(), 13);
        assert_eq!(words.worth_instead_of(place, &[stay]), WORTH_OF_A_UNIQUE_ONE);
        assert_eq!(OwnWords::new(&["Supabase"], &pieces).unknown().count(), 0);
    }

    /// "Close page" is not "close Pages".
    #[test]
    fn an_order_about_many_is_worth_little_in_the_place_of_one() {
        let pieces = pieces();
        let words = OwnWords::orders(&[Order::new("supa bases", Kind::App)], &pieces, |_| None);
        let place = words.begin(0).next().unwrap();
        let (supa, base, mo, stay) = (1, 2, 10, 13);
        for (text, worth) in [
            (&[supa, base][..], WORTH_OF_WHAT_IS_WRONG),
            (&[supa, base, mo], WORTH_OF_WHAT_IS_WRONG),
            (&[supa, stay], WORTH_OF_A_UNIQUE_ONE),
        ] {
            assert_eq!(words.worth_instead_of(place, text), worth, "{text:?}");
        }
    }

    #[test]
    fn a_word_is_found_wherever_its_letters_are() {
        let pieces = pieces();
        let words = OwnWords::new(&["base", "stage"], &pieces);
        for (text, is_there, is_all) in [
            (&[1, 3][..], true, false),
            (&[8, 2, 7], true, false),
            (&[4, 5, 6, 8], true, false),
            (&[5, 6, 8], true, true),
            (&[13, 14], false, false),
            (&[5], false, false),
            (&[], false, false),
        ] {
            assert_eq!(words.is_one_in(text, |_, _| true), is_there, "{text:?}");
            assert_eq!(words.is_one_in(text, |_, is_all| is_all), is_all, "{text:?}");
            assert!(!words.is_one_in(text, |kind, _| kind == Kind::Begins), "{text:?}");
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
