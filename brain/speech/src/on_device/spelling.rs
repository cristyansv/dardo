//! The user's own words, written as they write them.

use freefall_text::text::lower;
use freefall_text::unicode::without_marks;

/// The letters and digits of a word, small and without accents: what all ways
/// to write it have in common ("Supa base", "SUPABASE").
pub(super) fn letters(text: &str) -> String {
    let plain = without_marks(&lower(text));
    plain.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The text with each of these words in it as the user writes it.
pub(super) fn as_the_user_writes(text: &str, words: &[String]) -> String {
    let mut words: Vec<(&str, String)> = words.iter().map(|word| (word.trim(), letters(word))).collect();
    words.retain(|(_, letters)| !letters.is_empty());
    // "Claude Code" before "Claude".
    words.sort_by_key(|(_, letters)| std::cmp::Reverse(letters.len()));
    let (mut written, mut rest) = (String::with_capacity(text.len()), text);
    let mut is_within_a_word = false;
    while let Some(next) = rest.chars().next() {
        let found = words.iter().filter(|_| !is_within_a_word);
        let found = found
            .filter_map(|(word, letters)| Some((*word, after(rest, letters)?)))
            .next();
        if let Some((word, after)) = found {
            written.push_str(word);
            rest = after;
            continue;
        }
        written.push(next);
        rest = &rest[next.len_utf8()..];
        is_within_a_word = next.is_alphanumeric();
    }
    written
}

/// What comes after a word with these letters, when `text` begins with it.
fn after<'t>(text: &'t str, mut word: &str) -> Option<&'t str> {
    let mut has_gap = true;
    for (at, next) in text.char_indices() {
        if word.is_empty() {
            return (!next.is_alphanumeric()).then(|| &text[at..]);
        }
        let of_it = letters(next.encode_utf8(&mut [0; 4]));
        if of_it.is_empty() {
            // "Supa base", "Revenue-Cat"
            if has_gap || ![' ', '-'].contains(&next) {
                return None;
            }
            has_gap = true;
        } else {
            word = word.strip_prefix(&of_it)?;
            has_gap = false;
        }
    }
    word.is_empty().then_some("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn their_words_are_written_as_they_write_them() {
        let words = [
            "STAGE",
            "Supabase",
            "RevenueCat",
            "Marta Ferrús",
            "Claude",
            "Claude Code",
            "Ñu",
            " ",
        ];
        let words = words.map(str::to_owned);
        for (heard, written) in [
            ("Abre stage.", "Abre STAGE."),
            ("Stage, por favor", "STAGE, por favor"),
            ("¿Qué pone en supa base?", "¿Qué pone en Supabase?"),
            ("Supa Base's users", "Supabase's users"),
            ("Open Revenue-Cat and revenue cat.", "Open RevenueCat and RevenueCat."),
            ("Dile a marta ferrus que sí", "Dile a Marta Ferrús que sí"),
            ("claude code, claude", "Claude Code, Claude"),
            ("ñu", "Ñu"),
            // These are other words.
            ("The stages are backstage.", "The stages are backstage."),
            ("Supa, base", "Supa, base"),
            ("Supa  base", "Supa  base"),
            ("Supabas", "Supabas"),
            ("日本 stage", "日本 STAGE"),
            ("", ""),
        ] {
            assert_eq!(as_the_user_writes(heard, &words), written);
        }
        assert_eq!(as_the_user_writes("Abre stage.", &[]), "Abre stage.");
    }
}
