//! What the lines that ran left on the keyboard and the mouse.

use std::cell::RefCell;
use std::collections::BTreeSet;

use freefall_lines::Command;

use crate::keys::Held;
use crate::rules::Rules;
use crate::typed_line::TypedLine;
use crate::verdict::Verdict;

/// The keys and buttons the lines of a session hold down, and what they typed
/// since the last Return. One per session, shared by the gates of its tasks.
#[derive(Debug, Default)]
pub struct Keyboard {
    held: RefCell<BTreeSet<String>>,
    typed: RefCell<TypedLine>,
}

impl Keyboard {
    pub(crate) fn held(&self) -> BTreeSet<String> {
        self.held.borrow().clone()
    }

    pub fn restore_held(&self, held: BTreeSet<String>) {
        *self.held.borrow_mut() = held;
    }

    /// The line runs: what it holds and lets go.
    pub(crate) fn press(&self, cmd: &Command) {
        let mut held = self.held.borrow_mut();
        match (cmd.verb.as_str(), cmd.key()) {
            ("hold", key) => {
                held.insert(key.to_owned());
            }
            ("release", "all") => held.clear(),
            ("release", key) => {
                held.remove(key);
            }
            _ => {}
        }
    }

    /// What the rules say about the whole line typed so far, when `cmd` runs
    /// it.
    pub(crate) fn check_typed(&self, cmd: &Command, held: &Held, rules: &Rules) -> Option<Verdict> {
        self.typed.borrow().check(cmd, held, rules)
    }

    /// The line runs: what it types. After `press`.
    pub(crate) fn follow_typed(&self, cmd: &Command, held: &Held) {
        self.typed.borrow_mut().follow(cmd, held);
    }
}

#[cfg(test)]
impl Keyboard {
    pub(crate) fn holding(held: BTreeSet<String>, typed: &str, overflow: bool) -> Keyboard {
        let typed = TypedLine {
            text: typed.to_owned(),
            overflow,
        };
        Keyboard {
            held: held.into(),
            typed: typed.into(),
        }
    }

    pub(crate) fn typed(&self) -> (String, bool) {
        let typed = self.typed.borrow();
        (typed.text.clone(), typed.overflow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::line;

    #[test]
    fn a_key_is_held_until_a_line_lets_it_go() {
        let keyboard = Keyboard::default();
        for (text, held) in [
            ("hold cmd", vec!["cmd"]),
            ("hold mouse", vec!["cmd", "mouse"]),
            ("press shift+a", vec!["cmd", "mouse"]),
            ("release cmd", vec!["mouse"]),
            ("hold rightshift", vec!["mouse", "rightshift"]),
            ("release all", vec![]),
        ] {
            keyboard.press(&line(text));
            assert_eq!(keyboard.held().into_iter().collect::<Vec<_>>(), held, "{text}");
        }
    }
}
