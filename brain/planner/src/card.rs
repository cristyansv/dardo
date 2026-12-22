//! Long replies.

use freefall_lines::drawing::{Drawing, MAX_ANSWER, Shape};
use freefall_lines::{Command, Place, Verb};
use freefall_text::text::is_printable_char;

/// The bubble a `say` goes to shows four short lines for a few seconds.
const BUBBLE_CHARS: usize = 90;

/// The `answer` line that puts a `say` too long for the bubble on the answer
/// card too, which grows, scrolls and stays until the user closes it. A model
/// is told to write `answer` for those and often writes `say`.
pub fn for_long_reply(cmd: &Command) -> Option<Command> {
    let Verb::Say(text) = &cmd.verb else { return None };
    let text = text.trim();
    if text.chars().count() <= BUBBLE_CHARS && !text.contains('\n') {
        return None;
    }
    let is_shown = |c: &char| is_printable_char(*c) || matches!(c, '\n' | '\t');
    let card = Drawing {
        words: text.chars().take(MAX_ANSWER).filter(is_shown).collect(),
        ..Drawing::new(Shape::Answer, Place::Anywhere)
    };
    Some(Command::new(Verb::Draw(card)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::line;

    #[test]
    fn only_a_reply_that_does_not_fit_the_bubble_goes_on_the_card() {
        let card = |text: &str| for_long_reply(&line(text)).map(|card| card.to_string());
        assert_eq!(card("say \"short\""), None);
        assert_eq!(card(&format!("note \"{}\"", "x".repeat(200))), None);
        let long = "word ".repeat(30);
        for (said, shown) in [
            (long.as_str(), long.trim()),
            (r"one\ntwo", r"one\ntwo"),
            (&"y".repeat(5_000), &"y".repeat(MAX_ANSWER)),
        ] {
            assert_eq!(card(&format!("say \"{said}\"")), Some(format!("answer \"{shown}\"")));
        }
    }
}
