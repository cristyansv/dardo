//! The names of tabs and windows, as people say them.

use super::spelling::letters;

/// Those of what somebody used last come first, and nobody goes back further
/// than that by its name.
const MOST: usize = 40;
/// Longer ones are sentences: nobody says all of that.
const WORDS: usize = 3;
/// Shorter ones are like too many other words.
const LETTERS: usize = 4;
const BETWEEN: [&str; 6] = [" – ", " — ", " - ", " | ", " · ", ": "];

/// Of "✳ freefall — zsh" and "Invoices – Notes": "freefall", "Invoices", "Notes".
pub(super) fn said_of(names: &[String]) -> Vec<String> {
    let mut said: Vec<String> = Vec::new();
    for part in names.iter().take(MOST).flat_map(|name| parts(name)) {
        let is_word = |word: &&str| word.contains(char::is_alphanumeric);
        let is_short = part.split_whitespace().filter(is_word).count() <= WORDS;
        let has_letters = part.chars().filter(|c| c.is_alphabetic()).count() >= LETTERS;
        let is_known = said.iter().any(|known| letters(known) == letters(part));
        if is_short && has_letters && !is_known {
            said.push(part.trim().to_owned());
        }
    }
    said
}

fn parts(name: &str) -> Vec<&str> {
    let mut parts = vec![name];
    for sign in BETWEEN {
        parts = parts.into_iter().flat_map(|part| part.split(sign)).collect();
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_said_in_parts() {
        let said = |names: &[&str]| said_of(&names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>());
        assert_eq!(
            said(&["✳ freefall — zsh", "Invoices – Notes", "Free-fall", "Ana: Q3 | Slack"]),
            ["✳ freefall", "Invoices", "Notes", "Slack"],
            "each once, and what is too short is left out"
        );
        let nothing: [&str; 0] = [];
        for name in ["We're processing your order", "80×24", "2026", "", " – ", "a | b"] {
            assert_eq!(said(&[name]), nothing, "{name}");
        }
    }

    #[test]
    fn what_nobody_used_for_long_is_left_out() {
        let names: Vec<String> = (0..60).map(|n| format!("Report {n}")).collect();
        assert_eq!(said_of(&names).len(), MOST);
    }
}
