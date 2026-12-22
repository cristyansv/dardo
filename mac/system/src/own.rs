//! Which of Freefall's own windows hold what the agent drew: a screenshot may
//! show those, and none of the others.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

/// Shared by whoever shows the windows and whoever captures the screen.
#[derive(Clone, Default)]
pub struct OwnWindows(Arc<Mutex<BTreeSet<u32>>>);

impl OwnWindows {
    pub fn drawings(&self) -> BTreeSet<u32> {
        self.change(|drawings| drawings.clone())
    }

    /// On these, and on no other.
    pub fn draw_on(&self, windows: impl IntoIterator<Item = u32>) {
        self.change(|drawings| *drawings = windows.into_iter().collect());
    }

    /// It is closed, and its number may go to another window.
    pub fn forget(&self, window: u32) {
        self.change(|drawings| drawings.remove(&window));
    }

    fn change<T>(&self, change: impl FnOnce(&mut BTreeSet<u32>) -> T) -> T {
        change(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_knows_where_there_are_drawings_now() {
        let own = OwnWindows::default();
        own.clone().draw_on([1, 2]);
        own.forget(2);
        assert_eq!(own.drawings(), BTreeSet::from([1]));
        own.draw_on([3]);
        assert_eq!(own.drawings(), BTreeSet::from([3]));
    }
}
