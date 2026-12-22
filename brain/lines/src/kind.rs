//! A name with the word for what it is: "Bluetooth settings", "the Music folder".

use freefall_text::text::lower;
use freefall_text::unicode::without_marks;

use crate::links::is_link;

/// Beside that word or beside the name, and no part of either. In small letters without accents.
const AROUND: [&str; 27] = [
    "the", "my", "of", "for", "in", "system", "page", "de", "del", "el", "la", "los", "las", "mi", "mis", "en",
    "sistema", "pagina", "du", "des", "les", "fur", "di", "do", "da", "dos", "das",
];

/// The name without that word: "bluetooth", in small letters without accents. `None`: none of `kind` is beside it, or
/// there is nothing else.
pub(crate) fn named(name: &str, kind: &[&str]) -> Option<String> {
    if is_link(name) {
        return None;
    }
    let name = without_marks(&lower(name));
    let words = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    let words: Vec<&str> = words.collect();
    let is_name = |word: &&str| !kind.contains(word) && !AROUND.contains(word);
    let first = words.iter().position(is_name)?;
    let last = words.iter().rposition(is_name)?;
    let mut around = words[..first].iter().chain(&words[last + 1..]);
    let is_kind = around.any(|word| kind.contains(word));
    is_kind.then(|| words[first..=last].join(" "))
}
