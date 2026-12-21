//! Long replies.

use freefall_kernel::Frame;
use freefall_lines::commands::quote;
use freefall_lines::draw::MAX_ANSWER;
use freefall_lines::{Command, Parsed, parse_line};
use freefall_pycompat::text::is_printable_char;

/// The bubble a `say` goes to shows four short lines for a few seconds.
const BUBBLE_CHARS: usize = 90;

/// The `answer` line that puts a `say` too long for the bubble on the answer
/// card too, which grows, scrolls and stays until the user closes it. A model
/// is told to write `answer` for those and often writes `say`.
pub fn for_long_reply(cmd: &Command, frame: &Frame) -> Option<Command> {
    let text = cmd.text().trim();
    if cmd.verb != "say" || (text.chars().count() <= BUBBLE_CHARS && !text.contains('\n')) {
        return None;
    }
    let shown = |c: &char| is_printable_char(*c) || matches!(c, '\n' | '\t');
    let text: String = text.chars().take(MAX_ANSWER).filter(shown).collect();
    let line = format!("answer {}", quote(&text));
    match parse_line(
        &line,
        Some(frame.width.into()),
        Some(frame.height.into()),
        cmd.index,
        None,
        false,
    )? {
        Parsed::Command(card) => Some(card),
        Parsed::Rejected(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{frame_at, line};

    #[test]
    fn only_a_reply_that_does_not_fit_the_bubble_goes_on_the_card() {
        let frame = frame_at(1, 0.0);
        let card = |text: &str| for_long_reply(&line(text), &frame);
        assert_eq!(card("say \"short\""), None);
        assert_eq!(card(&format!("note \"{}\"", "x".repeat(200))), None);
        let long = "word ".repeat(30);
        let shown = card(&format!("say \"{long}\"")).unwrap();
        assert_eq!((shown.verb.as_str(), shown.text()), ("answer", long.trim()));
        assert_eq!(card(r#"say "one\ntwo""#).unwrap().text(), "one\ntwo");
        assert_eq!(
            card(&format!("say \"{}\"", "y".repeat(1_900))).unwrap().text().len(),
            1_900
        );
    }
}
