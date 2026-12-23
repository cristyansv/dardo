//! The app that a line is for.

use freefall_protocol::NotDone;
use freefall_system::{App, Point, Process};

use super::{Runner, no_app};
use crate::order::{Refusal, Target};
use crate::places::Place;
use crate::workspace::Opening;

const ITSELF: &str = "Freefall does not act in itself; its menu and its settings are for the user's own hand";

impl Runner {
    /// Never Freefall itself. What accessibility tells a program to do in itself
    /// runs in the thread that asks: a press of its own icon closed its menu from
    /// the thread of the hands, and AppKit ended the program.
    pub(super) fn process_of(&self, app: &Target) -> Result<Process, Refusal> {
        let by_name = || self.desk.process(self.desk.app(&app.name)?.pid);
        let process = app.shared.or_else(by_name).filter(|process| self.is_running(*process));
        match process.ok_or_else(no_app)? {
            // No other app is allowed, so nothing else helps.
            Process { pid, .. } if pid == std::process::id() as i32 => {
                Err(Refusal::saying(NotDone::BadCommand, ITSELF))
            }
            process => Ok(process),
        }
    }

    /// The app that a line is for when nothing comes to the front. Never Freefall
    /// itself, also when a line has just opened it: what comes next is not for
    /// the app that happens to be in front.
    pub(super) fn app_behind(&self, app: Option<&Target>, place: Option<Point>) -> Result<Process, Refusal> {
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
        match there.or_else(last).or_else(front).ok_or_else(no_app)? {
            Process { pid, .. } if pid == own => Err(Refusal::saying(NotDone::NoTargetApp, ITSELF)),
            process => Ok(process),
        }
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
