//! The app that a line is for.

use freefall_system::{Point, Process};

use super::Runner;
use crate::order::Target;

impl Runner {
    pub(super) fn process_of(&self, app: &Target) -> Option<Process> {
        let by_name = || self.desk.process(self.desk.app(&app.name)?.pid);
        app.shared.or_else(by_name).filter(|process| self.is_running(*process))
    }

    /// The app that a line is for when nothing comes to the front.
    pub(super) fn app_behind(&self, app: Option<&Target>, place: Option<Point>) -> Option<Process> {
        if let Some(app) = app {
            return self.process_of(app);
        }
        let own = std::process::id() as i32;
        let there = place.and_then(|place| self.desk.app_at(place, own));
        let there = there.and_then(|pid| self.desk.process(pid));
        let last = || self.app.filter(|app| self.is_running(*app));
        let front = || {
            let front = self.desk.front().filter(|front| front.pid != own)?;
            self.desk.process(front.pid)
        };
        there.or_else(last).or_else(front)
    }

    pub(super) fn is_running(&self, app: Process) -> bool {
        self.desk.process(app.pid) == Some(app)
    }
}
