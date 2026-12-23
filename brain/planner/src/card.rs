//! Long answers.

use freefall_lines::drawing::{Drawing, MAX_ANSWER, Shape};
use freefall_lines::{Command, Place, Verb};
use freefall_text::text::is_printable_char;

/// The bubble that says an answer shows four short lines for a few seconds.
const BUBBLE_CHARS: usize = 90;

/// The `answer` line for words that are too long for the bubble. It puts them on
/// the answer card, which grows, scrolls and stays until the user closes it.
pub fn answer_card(words: &str) -> Option<Command> {
    let words = words.trim();
    if words.chars().count() <= BUBBLE_CHARS && !words.contains('\n') {
        return None;
    }
    let is_shown = |c: &char| is_printable_char(*c) || matches!(c, '\n' | '\t');
    let card = Drawing {
        words: words.chars().take(MAX_ANSWER).filter(is_shown).collect(),
        ..Drawing::new(Shape::Answer, Place::Anywhere)
    };
    Some(Command::new(Verb::Draw(card)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_answer_that_does_not_fit_the_bubble_goes_on_the_card() {
        let card = |words: &str| answer_card(words).map(|card| card.to_string());
        assert_eq!(card("short\n"), None);
        let long = "word ".repeat(30);
        for (said, shown) in [
            (long.as_str(), long.trim()),
            ("one\ntwo", r"one\ntwo"),
            (&"y".repeat(5_000), &"y".repeat(MAX_ANSWER)),
        ] {
            assert_eq!(card(said), Some(format!("answer \"{shown}\"")));
        }
    }
}
