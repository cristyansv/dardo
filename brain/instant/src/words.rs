//! Taking a request apart, word by word.

use freefall_text::text::{is_space, lower, lstrip, rstrip, strip};
use freefall_text::unicode::{is_letter, without_marks};

use crate::pattern::fits;

const NAME: &str = "freefall";
/// What comes before a request.
const BEFORE: [&[&str]; 18] = [
    &["please"],
    &["hey"],
    &["ok"],
    &["okay"],
    &["now"],
    &["por", "favor"],
    &["porfa"],
    &["oye"],
    &["vale"],
    &["venga"],
    &["bueno"],
    &["eh"],
    &["a", "ver"],
    &["ahora"],
    &["y"],
    &["luego"],
    &["and"],
    &["then"],
];
/// They make a question of a request.
const ASKING: [&[&str]; 6] = [
    &["can", "you"],
    &["could", "you"],
    &["puedes"],
    &["podrias"],
    &["me", "puedes"],
    &["me", "podrias"],
];
const AFTER: [&[&str]; 5] = [&["please"], &["thanks"], &["por", "favor"], &["porfa"], &["gracias"]];

/// Spanish verbs as an order says them, and the other ways to ask for it.
const VERBS: [(&str, &[&str]); 42] = [
    ("abre", &["abrir", "abra", "abreme", "abrirme", "me abres"]),
    ("activa", &["activar"]),
    ("actualiza", &["actualizar"]),
    ("apaga", &["apagar", "me apagas"]),
    ("aprieta", &["apretar"]),
    ("baja", &["bajar", "bajame", "bajamos", "bajarme", "me bajas"]),
    ("busca", &["buscar"]),
    ("cambia", &["cambiar"]),
    ("captura", &["capturar", "capturame", "me capturas"]),
    ("cierra", &["cerrar", "cierrame", "cerrarme", "me cierras"]),
    ("cierralo", &["cerrarlo"]),
    ("cierralas", &["cerrarlas"]),
    ("cierralos", &["cerrarlos"]),
    ("copia", &["copiar"]),
    ("copialo", &["copiarlo"]),
    ("dale", &["darle"]),
    ("deshaz", &["deshacer", "deshace"]),
    ("deshazlo", &["deshacerlo"]),
    ("haz", &["hacer", "hazme", "hazle", "hacerme", "me haces"]),
    ("esconde", &["esconder"]),
    ("oculta", &["ocultar"]),
    ("para", &["parar", "me paras"]),
    ("pasa", &["pasar"]),
    ("pausa", &["pausar"]),
    ("pega", &["pegar"]),
    ("pegalo", &["pegarlo"]),
    ("pon", &["poner", "ponme", "ponerme", "me pones"]),
    ("presiona", &["presionar"]),
    ("pulsa", &["pulsar", "pulsale", "pulse"]),
    ("quita", &["quitar", "quitame", "me quitas"]),
    ("quitalas", &["quitarlas"]),
    ("quitalo", &["quitarlo"]),
    ("reanuda", &["reanudar"]),
    ("recarga", &["recargar"]),
    ("saca", &["sacar", "sacame", "sacarme", "me sacas"]),
    ("salta", &["saltar"]),
    ("selecciona", &["seleccionar"]),
    ("silencia", &["silenciar"]),
    ("sube", &["subir", "subeme", "subimos", "subirme", "me subes"]),
    ("toma", &["tomar"]),
    ("ve", &["ir", "vete", "vamos"]),
    ("vuelve", &["volver"]),
];

const A_BIT: [&str; 2] = ["[a] little|tiny|wee|bit [bit]", "un poco|poquito|pelin"];

const ARTICLES: [&str; 8] = ["a", "an", "the", "my", "some", "this", "that", "new"];
/// What joins two wishes, or says more about one.
const JOINING: [&str; 19] = [
    "and", "then", "in", "into", "on", "onto", "to", "with", "for", "from", "at", "about", "after", "before", "until",
    "so", "that", "which", "if",
];

/// A request without "please", "can you" and the name of the agent.
#[derive(Debug, PartialEq, Eq)]
pub struct Bare<'a> {
    pub words: &'a str,
    /// It was put as a question.
    pub asks: bool,
    is_named: bool,
    /// Something came before it: "okay", "please".
    had_more: bool,
}

impl Bare<'_> {
    /// People say it to each other, too: "can you mute?", "okay, pause". With
    /// the name of the agent they do not.
    pub fn is_for_anybody(&self) -> bool {
        !self.is_named && (self.asks || self.had_more && !self.words.contains(is_space))
    }
}

pub fn without_courtesies(request: &str) -> Bare<'_> {
    let bare = without_courtesies_before(request);
    let words = without_courtesies_after(bare.words);
    // "¿Me abres Slack?"
    let asks = bare.asks || plain(split_first(words).0) == "me";
    Bare { words, asks, ..bare }
}

pub fn without_courtesies_before(request: &str) -> Bare<'_> {
    let (mut rest, mut asks, mut is_named) = (request, false, false);
    let after_one = |request, all: &[&[&str]]| all.iter().find_map(|said| after(request, said));
    loop {
        if let Some(more) = after_one(rest, &BEFORE) {
            rest = more;
        } else if let Some(more) = after_one(rest, &ASKING) {
            (rest, asks) = (more, true);
        } else if let Some(more) = after(rest, &[NAME]) {
            (rest, is_named) = (more, true);
        } else {
            break;
        }
    }
    Bare {
        words: rest,
        asks,
        is_named,
        had_more: rest.len() < request.len(),
    }
}

pub fn without_courtesies_after(request: &str) -> &str {
    AFTER.iter().find_map(|said| before(request, said)).unwrap_or(request)
}

fn after<'a>(request: &'a str, said: &[&str]) -> Option<&'a str> {
    let between = |c: char| is_space(c) || c == ',';
    said.iter().try_fold(request, |request, word| {
        let (first, rest) = request.split_once(between)?;
        (plain(first) == *word).then(|| rest.trim_start_matches(between))
    })
}

fn before<'a>(request: &'a str, said: &[&str]) -> Option<&'a str> {
    let request = request.trim_end_matches(['.', '!', '?']);
    let before = said.iter().rev().try_fold(request, |request, word| {
        let (before, last) = split_last(request)?;
        (plain(last) == *word).then_some(before)
    })?;
    Some(before.strip_suffix(',').unwrap_or(before))
}

/// In small letters, without accents and the marks of a sentence.
fn plain(word: &str) -> String {
    without_marks(&lower(word.trim_matches(['.', '…', ',', '!', '¡', '?', '¿'])))
}

/// "Baja, baja un poco": without the first of two that are the same.
pub fn without_stutter(text: &str) -> &str {
    let (first, rest) = split_first(text);
    match plain(first) == plain(split_first(rest).0) && !rest.is_empty() {
        true => without_stutter(rest),
        false => text,
    }
}

/// The first of the words as an order says it, and how many words it takes:
/// "abre" for "abrir", for "ábreme" and for "me abres".
pub fn as_order<'a>(words: &[&'a str]) -> (&'a str, usize) {
    let is_said = |form: &&str| words.starts_with(&form.split(' ').collect::<Vec<_>>());
    let order = VERBS.iter().find_map(|(order, forms)| {
        let form = forms.iter().find(|form| is_said(form))?;
        Some((*order, form.split(' ').count()))
    });
    order.unwrap_or((words.first().unwrap_or(&""), 1))
}

/// The words without "a bit", also when they said it twice, and whether they had
/// it.
pub fn without_a_bit<'a>(words: &[&'a str]) -> (Vec<&'a str>, bool) {
    let is_a_bit = |from: usize, to: usize| A_BIT.iter().any(|pattern| fits(pattern, &words[from..to]));
    let ends = |from| (from + 1..=words.len()).rev().map(move |to| (from, to));
    match (0..words.len()).flat_map(ends).find(|&(from, to)| is_a_bit(from, to)) {
        Some((from, to)) => (without_a_bit(&[&words[..from], &words[to..]].concat()).0, true),
        None => (words.to_vec(), false),
    }
}

/// The first word, and what follows it.
pub fn split_first(text: &str) -> (&str, &str) {
    let end = text.find(is_space).unwrap_or(text.len());
    (&text[..end], lstrip(&text[end..]))
}

/// What comes before the last word, and that word. `None`: there is only one.
fn split_last(text: &str) -> Option<(&str, &str)> {
    let (space, c) = text.char_indices().rfind(|&(_, c)| is_space(c))?;
    Some((rstrip(&text[..space]), &text[space + c.len_utf8()..]))
}

/// The text without its first word when it is one of these.
pub fn without_first<'a>(text: &'a str, words: &[&str]) -> &'a str {
    match split_first(text) {
        (first, rest) if !rest.is_empty() && is_one_of(first, words) => rest,
        _ => text,
    }
}

/// The text without its last word when it is one of these.
pub fn without_last<'a>(text: &'a str, words: &[&str]) -> &'a str {
    match split_last(text) {
        Some((before, last)) if is_one_of(last, words) => before,
        _ => text,
    }
}

fn is_one_of(word: &str, words: &[&str]) -> bool {
    words.iter().any(|w| w.eq_ignore_ascii_case(word))
}

/// What stands in quotation marks, when nothing stands outside them.
pub fn quoted(text: &str) -> Option<&str> {
    let within = |(open, close)| strip(text).strip_prefix(open)?.strip_suffix(close);
    [('"', '"'), ('\'', '\''), ('“', '”'), ('“', '“')]
        .into_iter()
        .find_map(within)
}

/// More than a name or a text to type: "a reply to Anna", "Notes and Mail".
pub fn is_task(text: &str) -> bool {
    let mut words = text.split(|c| !is_word(c)).map(lower);
    let starts = words
        .clone()
        .next()
        .is_some_and(|first| ARTICLES.contains(&first.as_str()));
    starts || words.any(|word| JOINING.contains(&word.as_str())) || text.contains([',', ';', ':', '!', '?'])
}

/// What a word is made of.
pub fn is_word(c: char) -> bool {
    is_letter(c) || c.is_numeric() || c == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn courtesies_come_off_at_both_ends() {
        for (request, bare) in [
            ("please scroll", "scroll"),
            ("Hey Freefall, could you please click it, please!", "click it"),
            ("freefall,  scroll", "scroll"),
            ("open Amazon.com.", "open Amazon.com."),
            ("Vale. Abre Slack, por favor.", "Abre Slack"),
            ("Oye… ábreme Slack, porfa", "ábreme Slack"),
            // Nothing asked for, or part of a longer word.
            ("please", "please"),
            ("freefall.app", "freefall.app"),
            ("pleased", "pleased"),
            ("say please and go", "say please and go"),
            ("ñ please", "ñ"),
        ] {
            assert_eq!(without_courtesies(request).words, bare, "{request}");
        }
    }

    #[test]
    fn a_request_may_be_put_as_a_question() {
        for (request, asked) in [
            ("¿Puedes abrir Slack?", ("abrir Slack?", true)),
            ("¿Me puedes abrir Slack, por favor?", ("abrir Slack", true)),
            ("Vale, ¿podrías abrirlo?", ("abrirlo?", true)),
            ("¿Me abres Slack?", ("¿Me abres Slack?", true)),
            ("¿Abre Slack?", ("¿Abre Slack?", false)),
        ] {
            let Bare { words, asks, .. } = without_courtesies(request);
            assert_eq!((words, asks), asked, "{request}");
        }
    }

    #[test]
    fn a_verb_has_many_forms_and_one_order() {
        for (said, order) in [
            ("abre slack", ("abre", 1)),
            ("abrirme slack", ("abre", 1)),
            ("me abres slack", ("abre", 2)),
            ("abres slack", ("abres", 1)),
            ("me voy", ("me", 1)),
            ("", ("", 1)),
        ] {
            let words: Vec<&str> = said.split_whitespace().collect();
            assert_eq!(as_order(&words), order, "{said}");
        }
    }

    #[test]
    fn a_bit_is_how_much() {
        for (said, rest) in [
            ("sube un poco el volumen", "sube el volumen"),
            ("turn it up a little bit", "turn it up"),
            ("mas abajo un poquito un poquito", "mas abajo"),
            ("un poco", ""),
        ] {
            let words: Vec<&str> = said.split(' ').collect();
            let (without, had) = without_a_bit(&words);
            assert_eq!((without.join(" ").as_str(), had), (rest, true), "{said}");
        }
        assert_eq!(without_a_bit(&["un", "poema"]), (vec!["un", "poema"], false));
    }

    #[test]
    fn quotation_marks_hold_all_or_nothing() {
        for (text, inside) in [
            ("\"a, b\"", Some("a, b")),
            (" “hi” ", Some("hi")),
            ("“hi“", Some("hi")),
            ("'it's'", Some("it's")),
            ("\"\"", Some("")),
            ("\"", None),
            ("\"hi", None),
            ("hi \"there\"", None),
            ("„hi“", None),
        ] {
            assert_eq!(quoted(text), inside, "{text}");
        }
    }

    #[test]
    fn a_task_is_more_than_a_name() {
        for task in [
            "the end",
            "My Notes",
            "a-b",
            "Notes AND Mail",
            "what?",
            "3:30",
            "Mail/on",
        ] {
            assert!(is_task(task), "{task}");
        }
        for name in [
            "",
            "Notes",
            "newspaper",
            "island",
            "sandbox",
            "and_then",
            "Barnes & Noble",
            "ändern",
            "to2",
        ] {
            assert!(!is_task(name), "{name}");
        }
    }
}
