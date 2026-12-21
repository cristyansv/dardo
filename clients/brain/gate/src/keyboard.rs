//! What the lines that ran left behind on the keyboard and the mouse.

use std::cell::RefCell;
use std::collections::BTreeSet;

/// The keys and buttons the lines of a session hold down. One per session,
/// shared by the gates of its tasks.
#[derive(Debug, Default)]
pub struct Keyboard {
    held: RefCell<BTreeSet<String>>,
}

impl Keyboard {
    pub fn held(&self) -> BTreeSet<String> {
        self.held.borrow().clone()
    }

    pub fn restore_held(&self, held: BTreeSet<String>) {
        *self.held.borrow_mut() = held;
    }
}
