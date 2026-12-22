//! What the user asked for. The safety gate has to know it: a click on
//! something without a name is harmless or not by what it is for.

use std::cell::RefCell;

use freefall_text::text::{len, suffix};

/// Of what the user said, in characters. They see the end of it.
pub const MAX_WORDS: usize = 400;

#[derive(Default)]
pub struct Asked {
    /// Until they last finished talking.
    before: RefCell<String>,
    /// Since then. They may go on.
    now: RefCell<String>,
}

impl Asked {
    /// A request in writing.
    pub fn once(task: &str) -> Asked {
        Asked {
            before: RefCell::new(task.into()),
            ..Asked::default()
        }
    }

    pub fn hear(&self, words: &str, complete: bool) {
        if !complete {
            self.now.replace(words.into());
            return;
        }
        self.now.take();
        // "The other one, too" is about what they said before.
        let all = format!("{}\n{words}", self.before.take());
        self.before.replace(end(&all).trim().into());
    }

    pub fn words(&self) -> String {
        let (before, now) = (self.before.borrow(), self.now.borrow());
        format!("{before}\n{now}").trim().into()
    }
}

/// The last of it, when it is long.
pub fn end(words: &str) -> &str {
    suffix(words, len(words).saturating_sub(MAX_WORDS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_was_said_and_what_is_being_said() {
        let asked = Asked::default();
        assert_eq!(asked.words(), "");
        asked.hear("write to", false);
        assert_eq!(asked.words(), "write to");
        asked.hear("write to Ana", true);
        asked.hear("and", false);
        asked.hear("and send it", false);
        assert_eq!(asked.words(), "write to Ana\nand send it");
        asked.hear("and send it", true);
        assert_eq!(asked.words(), "write to Ana\nand send it", "once");
    }

    #[test]
    fn forgets_what_was_said_long_ago_and_nothing_of_a_request_in_writing() {
        let asked = Asked::default();
        asked.hear("send it", true);
        asked.hear(&"é".repeat(MAX_WORDS), true);
        assert_eq!(asked.words(), "é".repeat(MAX_WORDS));
        let task = "send it ".repeat(100);
        assert_eq!(Asked::once(&task).words(), task.trim());
    }
}
