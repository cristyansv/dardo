//! How far a scroll goes in the app that is there: a line knows only the
//! picture, and a page is what can be seen of what scrolls.

use freefall_lines::Reach;
use freefall_system::Point;

use super::Runner;
use crate::order::Action;
use crate::view::View;

/// As much as can be seen, less a little that stays to read on from.
const PAGE: f64 = 0.9;

/// Of a window that does not say what in it scrolls. Its bars are in it too.
const PAGE_OF_WINDOW: f64 = 0.7;

impl Runner {
    /// The same scroll by its distance in points. `None`: there is nothing to
    /// measure, or the app does not say. `app`: the only one it is for.
    pub(super) fn measured(&self, action: &Action, app: Option<i32>) -> Option<Action> {
        let Action::Scroll {
            at,
            reach: Some(Reach::Pages(pages)),
            ..
        } = *action
        else {
            return None;
        };
        let app = app.or_else(|| self.desk.app_at(at, std::process::id() as i32))?;
        let (at, page) = match View::at(&self.desk.glance(app), at) {
            Some(View { seen, .. }) if seen.contains(at) => (at, seen.h * PAGE),
            Some(View { seen, .. }) => (seen.center(), seen.h * PAGE),
            None => (at, self.window_height(app, at)? * PAGE_OF_WINDOW),
        };
        let (by, reach) = ((0.0, pages * page), None);
        Some(Action::Scroll { at, by, reach })
    }

    fn window_height(&self, app: i32, at: Point) -> Option<f64> {
        let mut windows = self.desk.windows().into_iter();
        let window = windows.find(|window| window.pid == app && window.area.contains(at))?;
        Some(window.area.h)
    }
}
