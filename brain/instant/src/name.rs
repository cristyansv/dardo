//! The name of an app or a folder, in what follows "open".

use freefall_text::text::{len, lower, split};
use freefall_text::unicode::without_marks;

use crate::words::{is_task, is_word, split_first, without_first, without_last};

/// Longer names are for the model.
const MAX_NAME: usize = 60;
const MAX_WORDS: usize = 4;

/// What makes a task of a name in Spanish: "Slack y dime…".
const JOINING: [&str; 15] = [
    "y", "e", "en", "con", "para", "por", "que", "a", "al", "desde", "hasta", "sobre", "luego", "si", "como",
];
/// No name begins with one of these.
const NOT_A_NAME: [&str; 21] = [
    "it", "un", "una", "unos", "unas", "otro", "otra", "otros", "otras", "este", "esta", "ese", "esa", "esto", "eso",
    "mas", "nuevo", "nueva", "todo", "todos", "todas",
];
/// Apps and folders of a Mac, and most often something else: the preview or
/// the settings of what is in front, or the app and not the folder.
const SELDOM_MEANT: [&str; 10] = [
    "home",
    "preview",
    "vista previa",
    "console",
    "consola",
    "settings",
    "ajustes",
    "configuracion",
    "buscar",
    "music",
];
/// "the Mail" is one that came.
const NOT_WITH_AN_ARTICLE: [&str; 2] = ["mail", "calendar"];

/// `overheard`: it may be for somebody else, or about something else. An app
/// that is called "the" something has a capital letter then: "el Spotify", and
/// not "la puerta".
pub fn name_to_open(said: &str, overheard: bool) -> Option<String> {
    let whole = without_first(said, &["the", "my", "el", "la", "los", "las", "mi", "mis"]);
    let has_article = whole != said;
    let name = without_kind(whole);
    let says_what = name != whole;

    let is_name = name.chars().all(|c| is_word(c) || " .'&+~/-".contains(c));
    let fits = len(name) <= MAX_NAME && split(name).len() <= MAX_WORDS;
    let low = without_marks(&lower(name));
    let words = split(&low);
    let is_nothing = ["tab", "window", "up"].contains(&low.as_str());
    let is_task = is_task(name)
        || words.first().is_none_or(|first| NOT_A_NAME.contains(first))
        || words.iter().any(|word| JOINING.contains(word))
        // "Monitor de Actividad" is an app, and "el correo de Ana" a mail.
        || has_article && !says_what && words.iter().any(|word| ["de", "del"].contains(word));
    if !is_name || !fits || is_nothing || is_task {
        return None;
    }
    let is_proper = name.chars().any(char::is_uppercase) && !NOT_WITH_AN_ARTICLE.contains(&low.as_str());
    let is_clear = says_what || !SELDOM_MEANT.contains(&low.as_str()) && (!has_article || is_proper);
    (is_clear || !overheard).then(|| name.to_owned())
}

/// "Downloads" for "Downloads folder" and "carpeta de Downloads".
fn without_kind(name: &str) -> &str {
    let (kind, rest) = split_first(name);
    let of_it = without_first(rest, &["de"]);
    match without_marks(&lower(kind)).as_str() {
        "aplicacion" | "carpeta" if !rest.is_empty() => of_it,
        // Not "App Store".
        "app" if of_it != rest => of_it,
        _ => without_last(without_last(name, &["app", "application"]), &["folder"]),
    }
}
