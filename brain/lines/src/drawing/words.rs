//! The words of a drawing.

use std::sync::LazyLock;

use freefall_text::pattern::{Flags, Pattern, group};
use freefall_text::text::{is_printable, is_printable_char, len, squash, strip};

use super::Shape;
use crate::quotes::unquote;

const MAX_LABEL: usize = 120;
const MAX_CARD: usize = 600;
pub const MAX_ANSWER: usize = 4000;

static ASKS_FOR_SECRET: LazyLock<Pattern> = LazyLock::new(|| {
    let asks = r"(?:enter|type|give|send|share|tell|provide|paste|input|write|re-?enter|confirm|submit|say|read out|what(?:'s| is))";
    let code = r"(?:verification|security|one[- ]time|2fa|login|sms|authentication) code";
    let secret = format!(r"(?:password|passcode|passphrase|pin|{code})s?");
    let flags = Flags {
        ignore_case: true,
        ..Flags::default()
    };
    Pattern::new(&format!(r"\b{asks}\b[^.\n]{{0,30}}?\b{secret}\b"), flags)
});
static LINK: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r"\[([^\]\n]*)\]\(([^)\n]*)\)"));
static BARE_LINK: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r"<([a-zA-Z][a-zA-Z0-9+.-]*:[^>\s]*)>"));

/// What a text in quotes puts on a drawing.
pub(super) fn read(quoted: &str, shape: Shape) -> Result<String, String> {
    let name = shape.name();
    let text = unquote(quoted);
    let text = match shape {
        Shape::Line | Shape::Stroke | Shape::Pen | Shape::Marker => return Err(format!("{name} takes no text")),
        Shape::Card => several_lines(&text, name, MAX_CARD)?,
        Shape::Answer => several_lines(&text, name, MAX_ANSWER)?,
        _ => one_line(&text, name)?,
    };
    match ASKS_FOR_SECRET.is_in(&text) {
        true => Err(format!(
            "{name} text asks for a password or code: Freefall never asks for one on screen"
        )),
        false => Ok(text),
    }
}

fn one_line(text: &str, name: &str) -> Result<String, String> {
    let text = squash(text);
    if len(&text) > MAX_LABEL || !is_printable(&text) {
        return Err(format!(
            "{name} text must be up to {MAX_LABEL} printable chars on one line"
        ));
    }
    Ok(text)
}

fn several_lines(text: &str, name: &str, limit: usize) -> Result<String, String> {
    let text = strip(text);
    if text.is_empty() {
        return Err(format!("{name} needs text"));
    }
    if len(text) > limit {
        return Err(format!("{name} text longer than {limit} chars"));
    }
    if !text.chars().all(|c| is_printable_char(c) || matches!(c, '\n' | '\t')) {
        return Err(format!("{name} text has control characters"));
    }
    Ok(without_links(text))
}

/// Nobody can press a link there: only its words stay.
fn without_links(text: &str) -> String {
    let text = LINK.replace(text, |link| group(link, 1).to_owned());
    BARE_LINK.replace(&text, |link| group(link, 1).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_asked_for_a_secret() {
        for (text, asks) in [
            ("Enter your password", true),
            ("what's the 2FA code?", true),
            ("Type it here. The password is safe", false),
            ("Passwords are in Settings", false),
        ] {
            assert_eq!(ASKS_FOR_SECRET.is_in(text), asks, "{text}");
        }
    }

    #[test]
    fn a_link_leaves_its_words() {
        for (text, left) in [
            ("see [the page](https://example.org) now", "see the page now"),
            ("<https://example.org/a>", "https://example.org/a"),
            ("[a] (b) <c>", "[a] (b) <c>"),
        ] {
            assert_eq!(without_links(text), left);
        }
    }
}
