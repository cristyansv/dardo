//! Words that wait to be sent.
//!
//! "Reply" opens the place to write in, and in some apps the same button sends
//! what is written there. What was typed before tells one from the other: it
//! asks from the first word on, until the user lets that go.
//!
//! What they only dictated stays where it is, with all that is written behind
//! it, until they say something that lets it go.

use freefall_lines::keys::LINE_BREAKS;
use freefall_lines::{Command, Element, Verb};

use crate::dictated::Text;
use crate::effect::Effect;
use crate::fields::takes_answers;
use crate::harmless::answers;
use crate::keys::Held;
use crate::verdict::Verdict;
use crate::words::sends;

#[derive(Debug, Default)]
pub(crate) struct Draft {
    pub(crate) waits: bool,
    /// Where they dictated a text that stays.
    dictated: Option<Field>,
}

/// By its app and by what that calls it. Without a name nobody knows it.
#[derive(Debug, PartialEq)]
struct Field {
    app: String,
    name: String,
}

impl Field {
    fn of(on: Option<&Element>) -> Field {
        Field {
            app: on.map(|on| on.app.clone()).unwrap_or_default(),
            name: on.map(Element::describe).unwrap_or_default(),
        }
    }
}

impl Draft {
    /// A button that answers, now that something is written. `on`: what the
    /// line acts on, if anybody knows.
    pub(crate) fn check(&self, cmd: &Command, on: Option<&Element>) -> Option<Verdict> {
        let button = on.filter(|on| self.waits && answers(cmd, on))?;
        let why = format!("target is {}, which may send what was typed", button.describe());
        Some(Verdict::confirm(why).doing([Effect::Sends]))
    }

    /// Whether a line that sends would send what they dictated. `text`: what they
    /// say of that now.
    pub(crate) fn stays(&self, cmd: &Command, on: Option<&Element>, held: &Held, text: &Text) -> bool {
        let Some(dictated) = self.dictated.as_ref().filter(|_| !breaks_a_line(cmd, held)) else {
            return false;
        };
        match text {
            Text::GoesOut => false,
            Text::Stays(_) if on.is_none() || dictated.name.is_empty() => true,
            _ if cmd.presses_return() => *dictated == Field::of(on),
            _ => on.is_some_and(|button| button.app == dictated.app),
        }
    }

    /// Whether a line that sends is there for what is written. A button that is
    /// called so can send something else.
    pub(crate) fn goes(&self, cmd: &Command, held: &Held) -> bool {
        (self.waits || cmd.presses_return()) && !breaks_a_line(cmd, held)
    }

    /// Follow a line that runs. `sent`: it was to send something, and the user
    /// let it or asked for it.
    pub(crate) fn follow(&mut self, cmd: &Command, on: Option<&Element>, held: &Held, sent: bool, text: &Text) {
        if sent {
            *self = Draft::default();
        } else if writes(cmd, held) && on.is_none_or(takes_answers) {
            let field = Field::of(on);
            self.waits = true;
            self.dictated = match text.is_in(cmd.typed()) {
                true => Some(field),
                // More of it, or something else.
                false => self.dictated.take().filter(|dictated| *dictated == field),
            };
        }
    }
}

/// The line starts a new one in the text: there is one in what it types, or its
/// Return sends nowhere.
fn breaks_a_line(cmd: &Command, held: &Held) -> bool {
    let keys = held.with_line(cmd);
    let sends_nowhere = keys.contains("shift") || keys.contains("option");
    cmd.typed().is_some_and(|text| !text.ends_with(LINE_BREAKS)) || cmd.presses_return() && sends_nowhere
}

/// Words go somewhere: typed ones, unless the keys held make shortcuts of
/// them, or the clipboard's.
fn writes(cmd: &Command, held: &Held) -> bool {
    match &cmd.verb {
        Verb::Press(keys) => keys.contains(&"v") && (keys.contains(&"cmd") || keys.contains(&"control")),
        _ => cmd.typed().is_some() && !held.makes_chords(),
    }
}

/// Return, or a button that sends or answers.
pub(crate) fn may_send(cmd: &Command, on: Option<&Element>) -> bool {
    cmd.presses_return() || on.is_some_and(|on| on.names().into_iter().any(sends))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{element, line, typed};

    fn after(lines: &[(&str, Option<&Element>, bool)]) -> bool {
        let mut draft = Draft::default();
        for (text, on, said_yes) in lines {
            let cmd = line(text);
            let sent = *said_yes && may_send(&cmd, *on);
            draft.follow(&cmd, *on, &Held::default(), sent, &Text::Unsaid);
        }
        draft.waits
    }

    #[test]
    fn what_was_typed_waits_for_a_yes_to_what_sends_it() {
        let message = element("AXTextArea", "Message");
        let [send, delete] = ["Send", "Delete"].map(|name| element("AXButton", name));
        let written = ("type \"Yes\"", Some(&message), false);
        for (then, on, said_yes, waits) in [
            ("click 5 5", &send, true, false),
            ("press return", &message, true, false),
            ("press cmd+return", &message, true, false),
            // It ran and nobody was asked: it may have made a new line.
            ("press return", &message, false, true),
            ("click 5 5", &delete, true, true),
            ("press left", &message, false, true),
        ] {
            assert_eq!(after(&[written, (then, Some(on), said_yes)]), waits, "{then} on {on:?}");
        }
        assert!(!after(&[("click 5 5", Some(&message), false)]));
    }

    #[test]
    fn a_shortcut_typed_under_a_held_key_writes_nothing() {
        let mut draft = Draft::default();
        draft.follow(&typed("w"), None, &["cmd"].into_iter().collect(), false, &Text::Unsaid);
        assert!(!draft.waits);
        draft.follow(
            &typed("w"),
            None,
            &["shift"].into_iter().collect(),
            false,
            &Text::Unsaid,
        );
        assert!(draft.waits);
    }
}
