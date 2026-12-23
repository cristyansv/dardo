//! The tab, the window or the app that somebody wants to go to.

use freefall_lines::apps::is_browser;
use freefall_lines::called::{Fit, fit};
use freefall_lines::{Nth, Tab};
use freefall_text::text::{len, lower, split, strip};
use freefall_text::unicode::{is_letter, without_marks};

use crate::Intent;
use crate::name::JOINING;
use crate::pattern::fits;
use crate::phrase::Situation;
use crate::words::{is_task, quoted, without_first};

/// Longer names are for the model.
const MAX_NAME: usize = 60;
const MAX_WORDS: usize = 5;
/// Without a verb. "La pestaña de Ana ya está abierta" only talks of one.
const MAX_WORDS_ALONE: usize = 3;

/// A speech model writes "tap" for the Spanish "tab".
const KINDS: [&str; 5] = ["pestana", "tab", "tap", "ventana", "window"];

/// What people say before a place, in Spanish and in English.
const TO_IN_SPANISH: [&str; 2] = [
    "ve|cambia|cambiame|pasa|pasame|vuelve|salta|llevame [de nuevo] [otra vez] a|al",
    "quiero ir|volver a|al",
];
const TO: [&str; 2] = ["go|switch|jump|change|move|get [back] to", "take|bring me [back] to"];
/// Before "la pestaña de Ana", they can also say one of these. Whoever closes or
/// drags one needs the model.
const SHOW_IN_SPANISH: [&str; 4] = [
    "abre|ensena|ensename|muestra|muestrame|trae|traeme|dame|busca|selecciona",
    "pon [en]",
    "me ensenas|muestras|traes",
    "quiero [ver]",
];
/// And before "the Ana tab" or "the tab called Ana".
const SHOW: [&str; 2] = ["open|show|find|select [me]", "bring|pull up"];

const ARTICLES: [&str; 8] = ["the", "my", "la", "el", "los", "las", "mi", "mis"];

/// They say which one by where it is or what it is like, or say something of it.
const NO_NAME: [&str; 9] = [
    "nueva|nuevo|otra|otro|misma|mismo|new|other|another|same",
    "siguiente|proxima|proximo|anterior|primera|primer|primero|segunda|segundo|tercera|tercer|tercero|ultima|ultimo",
    "next|previous|prev|last|first|second|third",
    "un|una|uno|dos|tres|cuatro|cinco|seis|siete|ocho|nueve|diez",
    "one|two|three|four|five|six|seven|eight|nine|ten",
    "izquierda|derecha|arriba|abajo|lado|atras|delante|fondo|casa|left|right",
    "esta|este|esa|ese|aquella|actual|antes|current",
    "abierta|cerrada|incognito|privada|emergente|dialogo|open|closed|private",
    "no|ya|es|se|me|ha|hay|tiene|donde|it|i|you|we|is|not|then|which",
];

/// Not "una": that is also what the clock says.
const NUMBERS: [&str; 12] = [
    "uno|one",
    "dos|two",
    "tres|three",
    "cuatro|four",
    "cinco|five",
    "seis|six",
    "siete|seven",
    "ocho|eight",
    "nueve|nine",
    "diez|ten",
    "once|eleven",
    "doce|twelve",
];
const PLACES: [&str; 9] = [
    "primer|primera|primero|first",
    "segundo|segunda|second",
    "tercer|tercera|tercero|third",
    "cuarto|cuarta|fourth",
    "quinto|quinta|fifth",
    "sexto|sexta|sixth",
    "septimo|septima|seventh",
    "octavo|octava|eighth",
    "noveno|novena|ninth",
];
/// More tabs than that nobody counts.
const MOST: u8 = 40;
/// In a browser the key for the ninth goes to the last one.
const WITH_A_KEY: u8 = 8;
const LAST: &str = "ultimo|ultima|last";

/// By the names of the apps.
const TERMINALS: [&str; 8] = [
    "alacritty",
    "ghostty",
    "hyper",
    "iterm2",
    "kitty",
    "terminal",
    "warp",
    "wezterm",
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

/// "Vete a Freefall": what is there of that name, and nothing else is needed to
/// know that it is an order. An app opens by its name, whether it runs or not,
/// unless that is all of the name of a tab: they may have been there last.
pub fn place_to_go_to(words: &[&str], said: &[&str], situation: &Situation) -> Option<Intent> {
    let is_to = |from: &usize| {
        [TO_IN_SPANISH, TO]
            .concat()
            .iter()
            .any(|way| fits(way, &words[..*from]))
    };
    let from = (1..words.len()).find(is_to)?;
    // "A la terminal", and "a la de Ana".
    let is_article = |word: &&&str| ARTICLES.contains(*word);
    let articles = words[from..].iter().take(1).filter(is_article).count();
    let of = usize::from(articles > 0 && matches!(words[from + articles..], ["de" | "del", ..]));
    let from = from + articles + of;

    let low = &words[from..];
    let name = said.get(said.len().checked_sub(low.len())?..)?.join(" ");
    let is_no_name = |word: &&str| NO_NAME.iter().any(|words| fits(words, &[word]));
    let says_which =
        name.contains(is_letter) && !low.iter().all(is_no_name) && !SELDOM_MEANT.contains(&&*low.join(" "));
    let best = |names: &[String]| names.iter().filter_map(|there| fit(&name, there)).min();
    let (open, app) = (best(situation.open), best(situation.apps));
    let goes_to_a_tab = open == Some(Fit::BEST) || open.is_some() && app.is_none();
    match says_which {
        true if goes_to_a_tab => Some(Intent::Tab(Tab::Named(name))),
        true if app.is_some() => Some(Intent::Open(name)),
        _ => None,
    }
}

/// "Dos", "la tres", "number four": each tab of the terminal has its number,
/// whatever is in front. Said in passing it is heard as a question: "¿Tres?".
pub fn number_alone(said: &str) -> Option<u8> {
    let said = said.trim_start_matches('¿').trim_end_matches(['.', '!', '?']);
    let low = without_marks(&lower(said));
    let words = split(&low);
    let (number, before) = words.split_last()?;
    let ways = ["[el|la|al] [numero]", "a la [numero]", "[the] [number]"];
    counted(number).filter(|_| is_one_of(&ways, before))
}

/// "Vete al tap dos", "go to the second tab": of the window in front. "Terminal
/// dos" is one of the terminal, whatever is in front.
pub fn numbered(words: &[&str], app: Option<&str>) -> Option<Intent> {
    let (number, before) = words.split_last()?;
    let of_the_terminal = [
        "terminal [numero|number]",
        "ve|cambia|pasa|salta|vuelve a [la] terminal [numero]",
        "go|switch|jump|change [back] to [the] terminal [number]",
    ];
    if is_one_of(&of_the_terminal, before) {
        return counted(number).map(Nth::At).map(in_the_terminal);
    }
    let by_number = [
        "tab|tap|pestana [numero|number]",
        "ve|cambia|pasa|salta|vuelve a|al [la|el] tab|tap|tapo|pestana [numero]",
        "go|switch|jump|change [back] to [the] tab [number]",
    ];
    // Not without a verb: "la segunda pestaña" can be the end of more.
    let by_place = [
        "ve|cambia|pasa|salta|vuelve [alla|ahi] a|al [la|el]",
        "go|switch|jump|change [back] to [the]",
    ];
    let nth = match words {
        _ if is_one_of(&by_number, before) => counted(number).map(Nth::At),
        [before @ .., place, "tab" | "tap" | "pestana"] if is_one_of(&by_place, before) => placed(place),
        _ => None,
    }?;
    match app? {
        app if is_a_terminal(app) => Some(in_the_terminal(nth)),
        app => in_a_browser(nth).filter(|_| is_browser(app)),
    }
}

/// By its name.
pub fn is_a_terminal(app: &str) -> bool {
    TERMINALS.contains(&&*lower(strip(app)))
}

/// "A la segunda", right after they went to another one, which was one of the
/// terminal or of a browser.
pub fn numbered_again(words: &[&str], of_the_terminal: bool) -> Option<Intent> {
    let place = match words {
        [before @ .., place, "one"] if fits("[go to] the", before) => place,
        [before @ .., place] if fits("[ve] a|al [la|el]", before) || fits("[go to] the", before) => place,
        _ => return None,
    };
    let nth = placed(place)?;
    match of_the_terminal {
        true => Some(in_the_terminal(nth)),
        false => in_a_browser(nth),
    }
}

fn is_one_of(ways: &[&str], words: &[&str]) -> bool {
    ways.iter().any(|way| fits(way, words))
}

fn counted(word: &str) -> Option<u8> {
    let nth = word.parse().ok().or_else(|| which(&NUMBERS, word));
    nth.filter(|nth| (1..=MOST).contains(nth))
}

fn placed(word: &str) -> Option<Nth> {
    let last = fits(LAST, &[word]).then_some(Nth::Last);
    which(&PLACES, word).map(Nth::At).or(last)
}

fn which(ways: &[&str], word: &str) -> Option<u8> {
    let at = ways.iter().position(|way| fits(way, &[word]))?;
    u8::try_from(at + 1).ok()
}

fn in_the_terminal(nth: Nth) -> Intent {
    Intent::Tab(Tab::OfTheTerminal(nth))
}

fn in_a_browser(nth: Nth) -> Option<Intent> {
    let key = match nth {
        Nth::At(nth) => Some(nth).filter(|nth| *nth <= WITH_A_KEY)?,
        Nth::Last => WITH_A_KEY + 1,
    };
    Some(Intent::Press(format!("cmd+{key}")))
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
    let (in_spanish, in_english) = ([&TO_IN_SPANISH[..], &SHOW_IN_SPANISH].concat(), [TO, SHOW].concat());
    // "Go to the Ana tab", and "abre Ana tab".
    if let [before @ .., "tab" | "window"] = words {
        let goes = |from: &usize| {
            [&in_english, &in_spanish]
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
    let (is_alone, is_spanish) = (before.is_empty(), is_in(&in_spanish, before));
    let is_one = match is_alone {
        true => is_of && after.len() <= 1 + MAX_WORDS_ALONE,
        // Not "show tab bar".
        false => is_spanish || is_called && is_in(&in_english, before),
    };
    let is_window = words[kind] == "ventana";
    is_one.then_some(Place {
        from: kind + 1 + usize::from(is_of || is_called),
        to: words.len(),
        is_described: is_window && !is_of && !is_called,
        is_in_a_room: is_window && is_alone || after.first() == Some(&"del"),
    })
}
