//! The phrases themselves.

use std::iter;

use freefall_kernel::Platform;
use freefall_lines::keys::{combo, joined};
use freefall_lines::links::link_error;
use freefall_lines::{MAX_TYPED, Nth, Tab};
use freefall_text::text::{len, lower, split, strip};
use freefall_text::unicode::without_marks;

use crate::Intent;
use crate::cards;
use crate::dictation;
use crate::last::Last;
use crate::link::link;
use crate::name::name_to_open;
use crate::orders;
use crate::scroll::{is_to_read, scroll};
use crate::tab::{number_alone, numbered, place_to_go_to, tab_to_go_to};
use crate::words::{
    as_order, split_first, without_a_bit, without_courtesies, without_courtesies_before, without_first, without_last,
    without_stutter,
};

const MAX_KEYS: usize = 5;
/// Around a text to type.
const ROOM_FOR_THE_VERB: usize = 16;
const QUOTATION_MARKS: [char; 7] = ['"', '\'', '“', '”', '‘', '«', '»'];
/// Return sends nothing there.
const MAIL: [&str; 5] = ["Mail", "Microsoft Outlook", "Outlook", "Spark", "Thunderbird"];

/// What the words alone do not say.
#[derive(Debug, Clone)]
pub struct Situation<'a> {
    pub platform: Platform,
    /// The app that input goes to, when it is known.
    pub app: Option<&'a str>,
    /// In seconds.
    pub now: f64,
    pub last: Option<Last>,
    /// The microphone is always open: some words are for somebody else.
    pub overheard: bool,
    /// The names of the tabs and windows that are open.
    pub open: &'a [String],
    /// And of the apps on this computer.
    pub apps: &'a [String],
}

/// Whether that begins a text to write, however it goes on: "escribe …", "can
/// you type …". Nothing else that people ask for takes minutes to say.
pub fn is_dictation(begins: &str) -> bool {
    let asked = without_courtesies_before(strip(begins));
    let words = asked.words.replace('’', "'");
    dictation::Order::read(&words, asked.asks, true).is_some()
}

/// The command that `text` asks for. `None`: it is a task for the model.
pub fn recognize(text: &str, situation: &Situation) -> Option<Intent> {
    let text = strip(text);
    if text.contains('\n') || len(text) > MAX_TYPED + ROOM_FOR_THE_VERB {
        return None;
    }
    let bare = without_courtesies(text);
    let last = situation.last.as_ref().filter(|last| last.is_fresh(situation.now));
    // The programs for the other systems show no cards and know no tabs.
    let is_mac = situation.platform == Platform::Macos;
    if let Some(nth) = number_alone(without_stutter(bare.words)) {
        // It may be the rest of a text that waits.
        let is_a_tab = is_mac && !bare.asks && !last.is_some_and(Last::waits);
        return is_a_tab.then_some(Intent::Tab(Tab::OfTheTerminal(Nth::At(nth))));
    }
    // "Okay, pause" is, and so is "okay, send it" unless a text waits for that.
    let is_for_anybody = situation.overheard && bare.is_for_anybody();
    if is_for_anybody && (bare.asks || !last.is_some_and(Last::waits)) {
        return None;
    }
    // Before anything else: "gracias" and "por favor" may be what to type.
    let asked = without_courtesies_before(text).words.replace('’', "'");
    if let Some(order) = dictation::Order::read(&asked, bare.asks, situation.overheard) {
        let is_mail = situation.app.is_some_and(|app| MAIL.contains(&app));
        return order.text(is_mail).map(Intent::Type);
    }
    let whole = without_stutter(bare.words.trim_start_matches(['¡', '¿']));
    let whole = if bare.asks { whole.trim_end_matches('?') } else { whole };
    let request = whole.replace('’', "'");
    let request = strip(request.trim_end_matches([' ', '.', '!']));
    // Dictation and keyboards leave accents out, or write them apart.
    let low = without_marks(&lower(request));
    let words = split(&low);
    let (verb, taken) = as_order(&words);
    let after_the_verb = |text| (0..taken).fold(text, |text, _| split_first(text).1);
    let rest = after_the_verb(request);
    match verb {
        // "Para la música" is also "for the music", and "para abajo" is a way.
        "para" if situation.overheard && !matches!(words[1..], ["abajo" | "arriba", ..]) => return None,
        // Of all keys, people say only Return to an open microphone.
        "press" if !situation.overheard => return chord(rest, situation.platform).map(Intent::Press),
        _ => {}
    }
    let words: Vec<&str> = iter::once(verb).chain(words.iter().skip(taken).copied()).collect();
    // Words in quotation marks are something to act on.
    if !request.contains(QUOTATION_MARKS) {
        let (words, little) = without_a_bit(&words);
        if is_mac && cards::are_to_go(&words, last.is_some_and(Last::shows)) {
            return Some(Intent::Clear);
        }
        if let Some(last) = last {
            let more = last.more(&words, little);
            if more.is_some() || is_for_anybody || last.is_unclear(&words) {
                return more;
            }
        }
        if let Some(order) = orders::named(&words, little) {
            return order.press(situation.platform, situation.app, little);
        }
        let click = || click(&words).filter(|_| !situation.overheard);
        let is_read = !situation.overheard || situation.app.is_some_and(is_to_read);
        if let Some(intent) = scroll(&words, little, is_read).map(Intent::Scroll).or_else(click) {
            return Some(intent);
        }
    }
    let goes = || {
        let said = split(request);
        numbered(&words, situation.app)
            .or_else(|| tab_to_go_to(&words, &said, situation.overheard).map(|name| Intent::Tab(Tab::Named(name))))
            .or_else(|| place_to_go_to(&words, &said, situation))
    };
    if let Some(intent) = is_mac.then(goes).flatten() {
        return Some(intent);
    }
    match verb {
        "open" | "abre" => to_open(after_the_verb(whole), rest, situation).map(Intent::Open),
        _ => None,
    }
}

/// An address, an app or a folder. `said`: with the end of the sentence, which
/// may belong to an address.
fn to_open(said: &str, name: &str, situation: &Situation) -> Option<String> {
    // The programs for the other systems open nothing.
    let opens = situation.platform == Platform::Macos;
    match link(said) {
        // The model must not try some other way what nobody may open.
        Some(link) => Some(link).filter(|link| opens || link_error(link).is_some()),
        None => name_to_open(name, situation.overheard).filter(|_| opens),
    }
}

/// "cmd+shift+t", "command shift t", "the return key".
fn chord(said: &str, platform: Platform) -> Option<String> {
    let keys = without_last(without_first(said, &["the"]), &["key", "keys"]);
    let keys = keys.replace('+', " ");
    let keys = split(&keys);
    if keys.len() > MAX_KEYS {
        return None;
    }
    let keys = combo(&keys.join("+"), platform == Platform::Windows)?;
    Some(joined(&keys))
}

fn click(words: &[&str]) -> Option<Intent> {
    let ([how @ .., "here" | "there" | "it" | "that"] | how) = words;
    match how {
        ["click"] => Some(Intent::Click),
        ["double", "click"] | ["double-click"] => Some(Intent::DoubleClick),
        ["right", "click"] | ["right-click"] => Some(Intent::RightClick),
        _ => None,
    }
}
