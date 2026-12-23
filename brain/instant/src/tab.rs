//! The name of a tab or a window, in what somebody says to go to it.

use freefall_text::text::len;
use freefall_text::unicode::is_letter;

use crate::name::JOINING;
use crate::pattern::fits;
use crate::words::{is_task, quoted, without_first};

/// Longer names are for the model.
const MAX_NAME: usize = 60;
const MAX_WORDS: usize = 5;
/// Without a verb. "La pestaña de Ana ya está abierta" only talks of one.
const MAX_WORDS_ALONE: usize = 3;

/// A speech model writes "tap" for the Spanish "tab".
const KINDS: [&str; 5] = ["pestana", "tab", "tap", "ventana", "window"];

/// What people say before "la pestaña de Ana". Whoever closes or drags one
/// needs the model.
const GOING_IN_SPANISH: [&str; 6] = [
    "ve|vete|vamos|cambia|cambiame|pasa|pasame|vuelve|salta|llevame a|al",
    "abre|ensena|ensename|muestra|muestrame|trae|traeme|dame|busca|selecciona",
    "pon [en]",
    "me ensenas|muestras|traes",
    "quiero ir a|al",
    "quiero [ver]",
];
/// And before "the Ana tab" or "the tab called Ana".
const GOING: [&str; 4] = [
    "go|switch|jump|change|move|get [back] to",
    "take|bring me [back] to",
    "open|show|find|select [me]",
    "bring|pull up",
];

const ARTICLES: [&str; 8] = ["the", "my", "la", "el", "los", "las", "mi", "mis"];

/// They say which one by where it is or what it is like, or say something of it.
const NO_NAME: [&str; 7] = [
    "nueva|nuevo|otra|otro|misma|mismo|new|other|another|same",
    "siguiente|proxima|anterior|primera|primer|segunda|tercera|ultima|next|previous|prev|last|first|second|third",
    "un|una|uno|dos|tres|cuatro|cinco|one|two|three|four|five",
    "izquierda|derecha|arriba|abajo|lado|atras|delante|fondo|casa|left|right",
    "esta|este|esa|ese|aquella|actual|antes|current",
    "abierta|cerrada|incognito|privada|emergente|dialogo|open|closed|private",
    "no|ya|es|se|me|ha|hay|tiene|donde|it|i|you|we|is|not|then|which",
];

/// Most often a part of the page or of the app in front.
const SELDOM_MEANT: [&str; 8] = [
    "home",
    "inicio",
    "settings",
    "preferences",
    "ajustes",
    "configuracion",
    "preferencias",
    "general",
];

/// `words`: as an order says them, in small letters and without accents.
/// `said`: as the user said them, where a verb can be two. `overheard`: it may
/// be for somebody else.
pub fn tab_to_go_to(words: &[&str], said: &[&str], overheard: bool) -> Option<String> {
    let place = find(words)?;
    let more = said.len().checked_sub(words.len())?;
    let name = said.get(more + place.from..more + place.to)?.join(" ");
    let name = name.strip_suffix("'s").unwrap_or(&name);
    let name = quoted(name).unwrap_or(name);
    let bare = without_first(name, &ARTICLES);
    let low = match words.get(place.from..place.to)? {
        [first, rest @ ..] if ARTICLES.contains(first) => rest,
        all => all,
    };

    let is_short = low.len() <= MAX_WORDS && len(bare) <= MAX_NAME;
    let is_no_name = |word: &str| JOINING.contains(&word) || NO_NAME.iter().any(|words| fits(words, &[word]));
    let is_task = is_task(bare)
        || low.iter().any(|word| is_no_name(word))
        // Another sentence begins.
        || low.iter().rev().skip(1).any(|word| word.ends_with('.'));
    let says_which = !low.is_empty() && bare.contains(is_letter) && !SELDOM_MEANT.contains(&&*low.join(" "));
    let is_unclear = place.is_described || overheard && (place.is_in_a_room || bare != name);
    let is_proper = bare.contains(char::is_uppercase);
    (is_short && !is_task && says_which && (is_proper || !is_unclear)).then(|| bare.to_owned())
}

/// Where the name stands in the words. A name has a capital letter where these
/// words can mean something else.
#[derive(Default)]
struct Place {
    from: usize,
    to: usize,
    /// "Pon la ventana grande".
    is_described: bool,
    /// "La ventana del salón".
    is_in_a_room: bool,
}

fn find(words: &[&str]) -> Option<Place> {
    let is_in = |ways: &[&str], before: &[&str]| ways.iter().any(|way| fits(way, before));
    // "Go to the Ana tab", and "abre Ana tab".
    if let [before @ .., "tab" | "window"] = words {
        let goes = |from: &usize| {
            [&GOING[..], &GOING_IN_SPANISH]
                .iter()
                .any(|ways| is_in(ways, &before[..*from]))
        };
        if let Some(from) = (1..before.len()).rev().find(goes) {
            return Some(Place {
                from: from + usize::from(ARTICLES.contains(&before[from])),
                to: before.len(),
                ..Place::default()
            });
        }
    }
    // "Ve a la pestaña de Ana".
    let kind = words.iter().position(|word| KINDS.contains(word))?;
    let before = match &words[..kind] {
        [before @ .., last] if ARTICLES.contains(last) => before,
        before => before,
    };
    let after = &words[kind + 1..];
    let is_of = matches!(after, ["de" | "del", ..]);
    let is_called = matches!(after, ["llamada" | "llamado" | "called" | "named" | "of" | "for", ..]);
    let (is_alone, is_spanish) = (before.is_empty(), is_in(&GOING_IN_SPANISH, before));
    let is_one = match is_alone {
        true => is_of && after.len() <= 1 + MAX_WORDS_ALONE,
        // Not "show tab bar".
        false => is_spanish || is_called && is_in(&GOING, before),
    };
    let is_window = words[kind] == "ventana";
    is_one.then_some(Place {
        from: kind + 1 + usize::from(is_of || is_called),
        to: words.len(),
        is_described: is_window && !is_of && !is_called,
        is_in_a_room: is_window && is_alone || after.first() == Some(&"del"),
    })
}
