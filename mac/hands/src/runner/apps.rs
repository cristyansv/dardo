//! The app that a line is for.

use freefall_protocol::NotDone;
use freefall_system::{App, Point, Process};

use super::Runner;
use crate::order::{Refusal, Target};
use crate::places::Place;
use crate::workspace::Opening;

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

    /// One that runs comes to the front, as with a click on it in the Dock. That
    /// it is there is seen before the Mac says so.
    pub(super) fn call_forward(&self, app: &App) -> Result<(), Refusal> {
        let path = app.path.clone().ok_or_else(|| Refusal::new(NotDone::OpenFailed))?;
        self.workspace.open(&Opening::Place(Place::App(path)), true).map(drop)
    }

    pub(super) fn is_running(&self, app: Process) -> bool {
        self.desk.process(app.pid) == Some(app)
    }
}
