//! A long utterance is transcribed in parts, and each begins with the last
//! seconds of the one before.
//!
//! Next to a cut a model hears words badly, and it ends every part with a full
//! stop, also in the middle of a sentence. So two parts are joined in the
//! middle of the words that both have.

use freefall_text::unicode::casefold;

/// More words than anybody says in those seconds.
const NEAR: usize = 30;
/// Fewer in common can be by chance.
const COMMON: usize = 3;

/// All that was said. `None`: the two have too little in common.
pub fn join(before: &str, rest: &str) -> Option<String> {
    let before: Vec<_> = before.split_whitespace().collect();
    let rest: Vec<_> = rest.split_whitespace().collect();
    let near = before.len().saturating_sub(NEAR);
    let (left, right) = (bare(&before[near..]), bare(&rest[..rest.len().min(NEAR)]));
    let common = |i: usize, j: usize| left[i..].iter().zip(&right[j..]).take_while(|(a, b)| a == b).count();
    let places = (0..left.len()).flat_map(|i| (0..right.len()).map(move |j| (i, j)));
    let (length, i, j) = places.map(|(i, j)| (common(i, j), i, j)).max()?;
    let half = length.div_ceil(2);
    let all = [&before[..near + i + half], &rest[j + half..]].concat();
    (length >= COMMON).then(|| all.join(" "))
}

/// The words without what differs between two hearings: capitals and marks.
fn bare(words: &[&str]) -> Vec<String> {
    let letters = |word: &&str| casefold(word).chars().filter(|c| c.is_alphanumeric()).collect();
    words.iter().map(letters).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_parts_meet_in_the_middle_of_what_both_have() {
        assert_eq!(
            join(
                "Prepara lo del lunes y envíaselo hoy a.",
                "Del lunes, y envíaselo hoy a Carlos para que lo mire."
            ),
            Some("Prepara lo del lunes y envíaselo hoy a Carlos para que lo mire.".to_owned())
        );
        // What they have in common may not reach to the end of the one, nor
        // begin with the other, and the last place counts.
        assert_eq!(
            join(
                "one two three four one two three four bad",
                "worse two three four five six"
            ),
            Some("one two three four one two three four five six".to_owned())
        );
        assert_eq!(
            join("One. Two three four.", "one two Three four five"),
            Some("One. Two Three four five".to_owned())
        );
    }

    #[test]
    fn two_parts_with_little_in_common_are_not_joined() {
        assert_eq!(join("I have to say that", "To say no is hard"), None);
        assert_eq!(join("", "some words"), None);
        assert_eq!(join("some words", ""), None);
        // What was said long before is no place to meet.
        let long = format!("one two three {}", "word ".repeat(40));
        assert_eq!(join(&long, "one two three"), None);
        assert_eq!(
            join("one two three", &format!("{} one two three", "word ".repeat(40))),
            None
        );
    }
}
