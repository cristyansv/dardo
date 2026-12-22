//! What is dictated word for word: "escribe hola, ¿qué tal?", "type see you
//! tomorrow and send it".
//!
//! The same verbs also ask for something to be written ("escribe un correo a
//! Ana", "write a poem"), or say where, how and to whom. That is for the
//! model, and so is what could be either: a wrong text is worse than a slow
//! one.

mod said;
mod signs;
mod vocabulary;

use freefall_lines::MAX_TYPED;
use freefall_text::text::{is_printable, is_space, len, lower, strip};
use freefall_text::unicode::without_marks;

use self::said::{Ends, Word, words};
use crate::pattern::fits;
use crate::words::{quoted, split_first, without_courtesies_after};

/// Nobody ends so, whatever they ask for: they are looking for the next word.
pub fn is_unfinished(said: &str) -> bool {
    signs::is_unfinished(&words(said))
}

/// "Escribe" asks for a text, or for something to be written.
const WRITES: &str = "escribe|teclea|dicta";
/// Only after "¿puedes…?": "escribir es difícil" asks for nothing.
const TO_WRITE: &str = "escribir|teclear|dictar";
/// "Escribe esto: hola."
const THIS: [&str; 4] = ["esto", "lo siguiente", "this", "the following"];

/// Return, by its name.
const ENTERS: [&str; 3] = [
    "[y|e|and] [luego|despues|then|ya] pulsa|presiona|aprieta|dale|press|hit|pulsar|dar|darle [a|al] [la|el|the] \
     [tecla] enter|intro|return [key]",
    "[y] [luego|despues] le das [a|al] [la] [tecla] enter|intro",
    "y|e|and enter|intro",
];
/// The same in a chat. In a mail Return is a new line.
const SENDS: [&str; 2] = [
    "y [luego|despues|ya] envialo|mandalo|envia|manda|enviarlo|mandarlo",
    "and [then] send [it|this|that]",
];
/// The longest of these ways, in words.
const LONGEST_ENDING: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dictation {
    pub text: String,
    /// Return follows it: "… y envíalo", "… and press enter".
    pub is_sent: bool,
}

/// An order to write, before anybody knows whether a text follows it.
pub struct Order<'a> {
    said: &'a str,
    /// Of the verb: "Escribe: hola", "Escribe. Hola".
    mark: Option<char>,
    /// What follows may have nothing to do with a text: "type B is better",
    /// "write good code".
    is_unsure: bool,
    asks: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Ending {
    None,
    Enters,
    Sends,
}

impl<'a> Order<'a> {
    /// `None`: it begins with another verb. `asks`: it was put as a question,
    /// as in "¿puedes escribir…?". `overheard`: "type" may be the noun.
    pub fn read(request: &'a str, asks: bool, overheard: bool) -> Option<Order<'a>> {
        let (verb, said) = without_its_pronoun(request).unwrap_or_else(|| split_first(request));
        // "¿Escribe Marta?", "'type hello'"
        let read = words(verb.strip_prefix(char::is_alphabetic).and(Some(verb))?);
        let is_one_of = |verbs: &str| read.first().is_some_and(|word| fits(verbs, &[&word.key]));
        let is_unsure = match () {
            () if is_one_of(WRITES) || asks && is_one_of(TO_WRITE) => false,
            () if is_one_of("type") => overheard,
            () if is_one_of("write") => true,
            () => return None,
        };
        let mark = verb.chars().next_back().filter(|c| !c.is_alphanumeric());
        let order = Order {
            said,
            mark,
            is_unsure: is_unsure && mark != Some(':'),
            asks,
        };
        Some(match after_this(said) {
            Some(said) => Order {
                said,
                mark: Some(':'),
                is_unsure: false,
                ..order
            },
            None => order,
        })
    }

    /// `is_mail`: the app in front writes mails. `None`: a model has to read
    /// it.
    pub fn text(&self, is_mail: bool) -> Option<Dictation> {
        let said = match self.said.starts_with(['"', '\'', '“']) {
            true => without_courtesies_after(self.said),
            false => self.said,
        };
        // The mark is of the question to write it: "¿puedes escribir hola?".
        let said = match self.asks && !said.contains('¿') {
            true => said.trim_end_matches('?'),
            false => said,
        };
        // "… y envíalo, por favor"
        let bare = without_courtesies_after(said);
        let said = match ending(&words(bare)) {
            (_, Ending::None) => said,
            _ => bare,
        };
        let all = words(said);
        let (count, ending) = ending(&all);
        let said = all.get(count).map_or(said, |word| &said[..word.at]);
        let text = strip(said).trim_end_matches(',');
        let inside = quoted(text.trim_end_matches('.'));
        let is_text = inside.is_some() || {
            let words = &all[..count];
            // "Revisa el informe y envíalo" asks somebody else for both.
            let may_send = ending != Ending::Sends || signs::is_told(words);
            may_send && signs::is_a_text(words, self.is_unsure, self.asks, self.mark)
        };
        let text = inside.unwrap_or_else(|| without_last_stop(text));
        let fits = !text.is_empty() && len(text) <= MAX_TYPED && is_printable(text);
        // Marks that hold only a part of it, or have no end: which part?
        let is_whole = inside.is_some() || !text.starts_with(['"', '“']) && text.matches('"').count().is_multiple_of(2);
        (is_text && fits && is_whole && !(is_mail && ending == Ending::Sends)).then(|| Dictation {
            text: text.into(),
            is_sent: ending != Ending::None,
        })
    }
}

/// In one breath "escribe te dejo las llaves" is heard as "escríbete dejo las
/// llaves". The pronoun is of the text when it tells something there.
fn without_its_pronoun(request: &str) -> Option<(&str, &str)> {
    let (verb, _) = split_first(request);
    let key = without_marks(&lower(verb));
    let bare = WRITES.split('|').find(|bare| key.starts_with(bare))?;
    let (at, _) = verb.char_indices().nth(bare.len()).filter(|(_, c)| c.is_alphabetic())?;
    let (verb, said) = request.split_at(at);
    signs::tells_with_a_pronoun(&words(said)).then_some((verb, said))
}

/// What follows "esto:".
fn after_this(said: &str) -> Option<&str> {
    let (this, text) = said.split_once(':')?;
    let is_this = THIS.contains(&lower(this).as_str());
    (is_this && text.starts_with(is_space)).then(|| strip(text))
}

/// How many words come before the ending, and which one it is.
fn ending(words: &[Word]) -> (usize, Ending) {
    let keys: Vec<&str> = words.iter().map(|word| word.key.as_str()).collect();
    let longest = keys.len().saturating_sub(LONGEST_ENDING).max(1);
    let is_one_of = |ways: &[&str], from: usize| ways.iter().any(|way| fits(way, &keys[from..]));
    (longest..keys.len())
        .find_map(|from| match () {
            () if is_one_of(&ENTERS, from) => Some((from, Ending::Enters)),
            () if is_one_of(&SENDS, from) => Some((from, Ending::Sends)),
            () => None,
        })
        .unwrap_or((keys.len(), Ending::None))
}

/// The speech model ends everything with a full stop. A name, a search or a
/// command has none, and two sentences do.
fn without_last_stop(text: &str) -> &str {
    let bare = text.trim_end_matches(['.', '…']);
    // "cd ..", and one more for the end.
    if bare.ends_with(is_space) {
        return text.strip_suffix("...").map_or(text, |_| &text[..text.len() - 1]);
    }
    let mut words = words(bare);
    words.pop();
    match words.iter().any(|word| word.ends == Ends::Sentence) {
        true => text,
        false => bare,
    }
}
