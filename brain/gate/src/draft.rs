//! Words that wait to be sent.
//!
//! "Reply" opens the place to write in, and in some apps the same button sends
//! what is written there. What was typed before tells one from the other: it
//! asks from the first word on, until the user lets that go.

use freefall_lines::{Command, Element, Verb};

use crate::effect::Effect;
use crate::fields::return_may_send;
use crate::harmless::answers;
use crate::keys::Held;
use crate::verdict::Verdict;
use crate::words::sends;

#[derive(Debug, Default)]
pub(crate) struct Draft {
    waits: bool,
}

impl Draft {
    /// A button that answers, now that something is written. `on`: what the
    /// line acts on, if anybody knows.
    pub(crate) fn check(&self, cmd: &Command, on: Option<&Element>) -> Option<Verdict> {
        let button = on.filter(|on| self.waits && answers(cmd, on))?;
        let why = format!("target is {}, which may send what was typed", button.describe());
        Some(Verdict::confirm(why).doing([Effect::Sends]))
    }

    /// Follow a line that runs. `said_yes`: the user let it, or asked for it.
    pub(crate) fn follow(&mut self, cmd: &Command, on: Option<&Element>, held: &Held, said_yes: bool) {
        if said_yes && may_send(cmd, on) {
            self.waits = false;
        } else if writes(cmd, held) && on.is_none_or(|on| return_may_send(on, true)) {
            self.waits = true;
        }
    }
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
fn may_send(cmd: &Command, on: Option<&Element>) -> bool {
    cmd.presses_return() || on.is_some_and(|on| on.names().into_iter().any(sends))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{element, line, typed};

    fn after(lines: &[(&str, Option<&Element>, bool)]) -> bool {
        let mut draft = Draft::default();
        for (text, on, said_yes) in lines {
            draft.follow(&line(text), *on, &Held::default(), *said_yes);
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
        draft.follow(&typed("w"), None, &["cmd"].into_iter().collect(), false);
        assert!(!draft.waits);
        draft.follow(&typed("w"), None, &["shift"].into_iter().collect(), false);
        assert!(draft.waits);
    }
}
