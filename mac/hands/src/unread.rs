//! Claude Code keeps what comes while it is busy, and reads it later. The key that sent it has gone out as well as any
//! other: only the screen tells.

use freefall_protocol::NotDone;
use freefall_protocol::brain::Unread;
use freefall_system::{Desk, Handle};

use crate::keys::flags_of;
use crate::order::Refusal;
use crate::plan::{Event, Input};

/// Over the box and under it.
const LINE: char = '─';
/// Before what is in the box, and before what was sent.
const PROMPT: char = '❯';
const ANSWER: char = '⏺';
/// What it shows in an empty box while something waits. More may stand after it.
const EMPTY: &str = "Pressuptoeditqueuedmessages";
/// There a Return sends what waits.
const RETURN_HURRIES: &str = "Entertosendthemnow";
/// Under the last text that waits. One that is long has lost its end there.
const QUEUED: &str = "⎿Queued";
/// Under that, while it does so.
const COMPACTS: &str = "Compactingconversation";

/// A text at the moment when a key sends it.
#[derive(Clone)]
pub struct Sent {
    field: Handle,
    was: Was,
}

#[derive(Clone)]
enum Was {
    /// This was in the box.
    Written(String),
    /// Nothing was, and a text waited already. A Return does nothing for it.
    Waiting,
    /// The same, and the key hurries it.
    Hurried,
}

impl Sent {
    /// Before these keys go to that terminal. `None`: they send nothing. The error: they would do nothing now.
    pub fn by(keys: &[Event], desk: &dyn Desk, terminal: i32) -> Result<Option<Sent>, Refusal> {
        let control = flags_of(["control"]);
        let has = |key, flags| {
            let mut keys = keys.iter();
            keys.any(|event| event.input == Input::KeyDown(key) && event.flags == flags)
        };
        let returns = has("return", 0) || has("enter", 0);
        // One shortcut of two.
        let hurries = has("x", control) || has("s", control);
        let field = (returns || hurries).then(|| desk.elements(terminal).focused());
        let shows = |field: Handle| shown(&field).map(|shown| (field, shown));
        let Some((field, shown)) = field.flatten().and_then(shows) else {
            return Ok(None);
        };
        let was = match (boxed(&shown), waits(&shown)) {
            (Some(text), _) if returns && !text.is_empty() => Was::Written(text.into()),
            // It answers a question there.
            (None, _) if returns => return Ok(None),
            (_, None) => return Ok(None),
            // Nothing hurries what waits until that is done, so no key is pressed for it.
            (_, Some(Unread::Compacting)) => return Err(Refusal::new(NotDone::Compacting)),
            _ if returns && !shown.contains(RETURN_HURRIES) => Was::Waiting,
            _ => Was::Hurried,
        };
        Ok(Some(Sent { field, was }))
    }

    /// `None`: it was read, or nobody can say.
    pub fn now(&self) -> Option<Unread> {
        let shown = shown(&self.field)?;
        match (&self.was, waits(&shown)) {
            (Was::Written(text), _) if boxed(&shown) == Some(text) => Some(Unread::Sending),
            (Was::Hurried, Some(Unread::Queued)) => Some(Unread::Sending),
            (_, waits) => waits,
        }
    }
}

/// Without white space: a program breaks its lines where its window ends.
fn shown(field: &Handle) -> Option<String> {
    Some(field.value()?.split_whitespace().collect())
}

/// What is written in its box. `None`: there is no box.
fn boxed(shown: &str) -> Option<&str> {
    let (above, _) = shown.rsplit_once(LINE)?;
    let (_, written) = above.trim_end_matches(LINE).rsplit_once(LINE)?;
    let text = written.strip_prefix(PROMPT)?;
    Some(if text.starts_with(EMPTY) { "" } else { text })
}

/// Whether something waits over its box, and for what.
fn waits(shown: &str) -> Option<Unread> {
    let (_, under) = shown.rsplit_once(QUEUED)?;
    let (over_the_box, _) = under.split_once(LINE)?;
    if over_the_box.contains([PROMPT, ANSWER]) {
        // The conversation went on: it is an old one.
        return None;
    }
    Some(match over_the_box.contains(COMPACTS) {
        true => Unread::Compacting,
        false => Unread::Queued,
    })
}

#[cfg(test)]
mod tests {
    use freefall_system::testing::{FakeDesk, FakeElement};
    use freefall_system::{Attribute, Element as _};

    use super::*;

    const TERMINAL: i32 = 700;

    // As Claude Code 2.1.356 shows them, in a narrow window.
    const AT_REST: &str = "
✻ Cooked for 0s · done 11:43 PM
────────────────────────────────────────
❯\u{a0}and now say hello
────────────────────────────────────────
  ⏸ manual mode on";
    const READ: &str = "
✻ Cooked for 0s · done 11:43 PM
❯ and now say hello
✻ Moonwalking…
────────────────────────────────────────
❯\u{a0}
────────────────────────────────────────
  ⏸ manual mode on · esc to interrupt";
    const WAITS: &str = "
⏺ 1
  2
❯ and now say hello
  ⎿  Queued · ctrl+x ctrl+s to send now
────────────────────────────────────────
❯\u{a0}Press up to edit queued messages
────────────────────────────────────────
  ⏸ manual mode on · esc to interrupt";
    const ONE_MORE: &str = "
❯ and now say hello
  ⎿  Queued · ctrl+x ctrl+s to send now
────────────────────────────────────────
❯\u{a0}and the second
────────────────────────────────────────
  ⏸ manual mode on";
    const SPEAKS_OF_IT: &str = "
❯ and now say hello
  ⎿  Queued · ctrl+x ctrl+s to send now
────────────────────────────────────────
❯\u{a0}what is \"Compacting conversation\"?
────────────────────────────────────────
  ⏸ manual mode on";
    /// The second one is long.
    const TWO_WAIT: &str = "
❯ and now say hello
❯ word0 word1 word2 word3 word4 word5
  word6 word7 word8 word9 word10 word11
  … +3 lines
  ⎿  Queued · ctrl+x ctrl+s to send now
────────────────────────────────────────
❯\u{a0}
────────────────────────────────────────
  ⏸ manual mode on · esc to interrupt";
    const COMPACTS: &str = "
❯ /compact
❯ and now say hello
  ⎿  Queued · ctrl+x ctrl+s to send now
✽ Compacting conversation… (4s)
  ⎿  Tip: Run tasks in the cloud while
     you keep coding locally
────────────────────────────────────────
❯\u{a0}Press up to edit queued messages
────────────────────────────────────────
  ⏸ manual mode on · esc to interrupt";
    const COMPACTS_AND_MORE: &str = "
❯ and now say hello
  ⎿  Queued · ctrl+x ctrl+s to send now
✽ Compacting conversation… (4s)
────────────────────────────────────────
❯\u{a0}and the second
────────────────────────────────────────
  ⏸ manual mode on · esc to interrupt";
    /// What scrolled away before it was read is still there in Terminal.
    const READ_LATER: &str = "
❯ and now say hello
  ⎿  Queued · ctrl+x ctrl+s to send now
❯ and now say hello
⏺ Hello!
────────────────────────────────────────
❯\u{a0}
────────────────────────────────────────
  ⏸ manual mode on";
    const ANSWERED: &str = "
❯ and now say hello
  ⎿  Queued · ctrl+x ctrl+s to send now
⏺ Hello!
────────────────────────────────────────
❯\u{a0}
────────────────────────────────────────
  ⏸ manual mode on";
    const ASKS: &str = "
────────────────────────────────────────
 Do you want to proceed?
 ❯ 1. Yes
   2. No
────────────────────────────────────────
 Esc to cancel";
    const ASKS_WHILE_IT_WAITS: &str = "
❯ and now say hello
  ⎿  Queued · ctrl+x ctrl+s to send now
────────────────────────────────────────
 Do you want to proceed?
 ❯ 1. Yes
   2. No
────────────────────────────────────────
 Esc to cancel";
    const SHELL: &str = "$ git status";

    fn press(modifier: Option<&'static str>, key: &'static str) -> Vec<Event> {
        let event = |key| Event {
            input: Input::KeyDown(key),
            flags: flags_of(modifier),
        };
        modifier.into_iter().chain([key]).map(event).collect()
    }

    /// Its program has these words, too.
    fn says_that_a_return_hurries(shown: &str) -> String {
        shown.replace("queued messages", "queued messages, Enter to send them now")
    }

    fn control(key: &'static str) -> Vec<Event> {
        press(Some("control"), key)
    }

    /// What is known before the key, and then once the terminal shows `after`.
    fn sent(keys: &[Event], before: &str, after: &str) -> Result<Option<[Option<Unread>; 2]>, Refusal> {
        let (desk, field) = (
            FakeDesk::new(),
            FakeElement::new("AXTextArea").holding(before).writing(),
        );
        let root = FakeElement::new("AXApplication").of(TERMINAL);
        desk.describe(
            TERMINAL,
            root.with("AXFocusedUIElement", Attribute::Element(field.clone())),
        );
        Ok(Sent::by(keys, &desk, TERMINAL)?.map(|sent| {
            let at_once = sent.now();
            field.set("AXValue", Attribute::Text(after.into()));
            [at_once, sent.now()]
        }))
    }

    #[test]
    fn a_return_is_followed_until_the_box_is_empty() {
        for (before, after, then) in [
            (AT_REST, READ, None),
            (AT_REST, WAITS, Some(Unread::Queued)),
            (AT_REST, COMPACTS, Some(Unread::Compacting)),
            (ONE_MORE, TWO_WAIT, Some(Unread::Queued)),
            (COMPACTS_AND_MORE, COMPACTS, Some(Unread::Compacting)),
            (AT_REST, SPEAKS_OF_IT, Some(Unread::Queued)),
            (AT_REST, READ_LATER, None),
            (AT_REST, ANSWERED, None),
            (AT_REST, "", None),
        ] {
            for name in ["return", "enter"] {
                let came = sent(&press(None, name), before, after);
                assert_eq!(came, Ok(Some([Some(Unread::Sending), then])), "{after}");
            }
        }
    }

    #[test]
    fn what_waits_already_goes_on_waiting_unless_it_is_hurried() {
        const SENDING: Option<Unread> = Some(Unread::Sending);
        let hurries = &says_that_a_return_hurries(WAITS);
        for (keys, before, at_once, after, then) in [
            (control("x"), WAITS, SENDING, WAITS, SENDING),
            (control("s"), WAITS, SENDING, WAITS, SENDING),
            (control("s"), WAITS, SENDING, READ, None),
            // There is nothing in the box.
            (
                press(None, "return"),
                WAITS,
                Some(Unread::Queued),
                WAITS,
                Some(Unread::Queued),
            ),
            (press(None, "return"), hurries, SENDING, hurries, SENDING),
            (press(None, "return"), hurries, SENDING, READ, None),
        ] {
            let came = sent(&keys, before, after);
            assert_eq!(came, Ok(Some([at_once, then])), "{keys:?} {before} {after}");
        }
    }

    #[test]
    fn nothing_hurries_what_waits_until_it_has_compacted() {
        let says_so = &says_that_a_return_hurries(COMPACTS);
        for (keys, shown) in [
            (control("x"), COMPACTS),
            (control("s"), COMPACTS),
            (press(None, "return"), COMPACTS),
            (press(None, "return"), says_so),
            (press(None, "enter"), COMPACTS),
            // That sends another one.
            (control("s"), COMPACTS_AND_MORE),
        ] {
            assert_eq!(
                sent(&keys, shown, shown),
                Err(Refusal::new(NotDone::Compacting)),
                "{keys:?}"
            );
        }
    }

    #[test]
    fn other_keys_and_other_programs_send_nothing_that_could_wait() {
        for (keys, before) in [
            (press(None, "return"), SHELL),
            (press(None, "return"), READ),
            (press(None, "return"), ASKS),
            (press(None, "return"), ASKS_WHILE_IT_WAITS),
            // A new line in the box.
            (press(Some("shift"), "return"), AT_REST),
            (control("s"), AT_REST),
            (control("x"), READ_LATER),
            (press(None, "s"), WAITS),
            (control("c"), COMPACTS),
        ] {
            assert_eq!(sent(&keys, before, READ), Ok(None), "{keys:?} {before}");
        }
    }
}
