//! Freefall's own windows, for the parts of the app that must not mistake
//! them for somebody else's.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use crate::place::Rect;

/// Shared by whoever shows the windows, whoever clicks and whoever captures.
#[derive(Clone, Default)]
pub struct OwnWindows(Arc<Mutex<Known>>);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Known {
    /// Windows a click falls through.
    pub click_through: BTreeSet<u32>,
    /// Parts of them that take clicks all the same.
    taking_clicks: BTreeMap<&'static str, Vec<Rect>>,
    /// Windows with what the agent drew, when screenshots may show it.
    pub drawings: BTreeSet<u32>,
}

impl Known {
    pub fn taking_clicks(&self) -> impl Iterator<Item = Rect> {
        self.taking_clicks.values().flatten().copied()
    }
}

impl OwnWindows {
    pub fn now(&self) -> Known {
        self.change(|known| known.clone())
    }

    pub fn click_through(&self, windows: impl IntoIterator<Item = u32>) {
        self.change(|known| known.click_through.extend(windows));
    }

    /// Its windows are gone, or take every click from now on.
    pub fn forget(&self, windows: impl IntoIterator<Item = u32>) {
        self.change(|known| {
            for window in windows {
                known.click_through.remove(&window);
                known.drawings.remove(&window);
            }
        });
    }

    /// `part`: of the app, which knows only its own areas.
    pub fn take_clicks(&self, part: &'static str, areas: Vec<Rect>) {
        self.change(|known| known.taking_clicks.insert(part, areas));
    }

    pub fn draw_on(&self, windows: impl IntoIterator<Item = u32>) {
        self.change(|known| known.drawings = windows.into_iter().collect());
    }

    fn change<T>(&self, change: impl FnOnce(&mut Known) -> T) -> T {
        change(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_of_the_app_says_only_what_is_its_own() {
        let ours = OwnWindows::default();
        ours.click_through([1, 2, 3]);
        ours.draw_on([2]);
        let pill = Rect::new(0.0, 0.0, 10.0, 10.0);
        ours.clone().take_clicks("pill", vec![pill]);
        ours.take_clicks("drawings", vec![]);
        ours.forget([2]);
        let known = ours.now();
        assert_eq!(known.click_through, BTreeSet::from([1, 3]));
        assert!(known.drawings.is_empty());
        assert_eq!(known.taking_clicks().collect::<Vec<_>>(), [pill]);
        ours.take_clicks("pill", vec![]);
        assert_eq!(ours.now().taking_clicks().count(), 0);
    }
}
