//! Taking a request apart, word by word.

use freefall_text::text::{is_space, lower, lstrip, rstrip, strip};
use freefall_text::unicode::is_letter;

const COURTESIES: [&[&str]; 5] = [
    &["please"],
    &["hey", "freefall"],
    &["freefall"],
    &["can", "you"],
    &["could", "you"],
];

const ARTICLES: [&str; 8] = ["a", "an", "the", "my", "some", "this", "that", "new"];
/// What joins two wishes, or says more about one.
const JOINING: [&str; 19] = [
    "and", "then", "in", "into", "on", "onto", "to", "with", "for", "from", "at", "about", "after", "before", "until",
    "so", "that", "which", "if",
];

/// The request without "please", "can you" and the name of the agent.
pub fn without_courtesies(request: &str) -> &str {
    let mut request = request;
    while let Some(rest) = COURTESIES.iter().find_map(|said| after(request, said)) {
        request = rest;
    }
    match split_last(request.trim_end_matches(['.', '!'])) {
        Some((before, last)) if last.eq_ignore_ascii_case("please") => before.strip_suffix(',').unwrap_or(before),
        _ => request,
    }
}

fn after<'a>(request: &'a str, said: &[&str]) -> Option<&'a str> {
    let between = |c: char| is_space(c) || c == ',';
    said.iter().try_fold(request, |request, word| {
        let (first, rest) = request.split_once(between)?;
        first
            .eq_ignore_ascii_case(word)
            .then(|| rest.trim_start_matches(between))
    })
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
            // Nothing asked for, or part of a longer word.
            ("please", "please"),
            ("freefall.app", "freefall.app"),
            ("pleased", "pleased"),
            ("say please and go", "say please and go"),
            ("ñ please", "ñ"),
        ] {
            assert_eq!(without_courtesies(request), bare, "{request}");
        }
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
