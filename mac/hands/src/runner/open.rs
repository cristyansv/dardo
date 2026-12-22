//! Opening an app, a folder or a link.

use std::path::{Path, PathBuf};
use std::time::Instant;

use freefall_lines::links::{is_link, link_error};
use freefall_protocol::Mode;

use super::Runner;
use crate::order::{Done, Refusal, Scope, Target};
use crate::places::{self, Place};
use crate::workspace::Opening;

const NOT_ALLOWED: &str = "off_target_app";

impl Runner {
    pub(super) fn open(&mut self, name: &str, scope: &Scope) -> Result<Done, Refusal> {
        let opening = self.resolve(name, scope.app.as_ref())?;
        let mut done = Done::since(Instant::now());
        if scope.mode == Mode::DryRun {
            return Ok(done);
        }
        let is_drive = scope.mode == Mode::Drive;
        let opened = self.workspace.open(&opening, is_drive)?;
        match opening {
            Opening::Place(Place::App(_)) if is_drive => done.opened = Some(opened.name),
            // A folder is shown, and nobody types into it.
            Opening::Place(Place::Folder(_)) => {}
            // It stays behind, so nothing else says where the next keys go.
            _ if !is_drive => self.app = self.desk.process(opened.pid),
            _ => {}
        }
        Ok(done)
    }

    /// With an app to act in, only that app opens, and links in it.
    fn resolve(&self, name: &str, app: Option<&Target>) -> Result<Opening, Refusal> {
        let not_allowed = || Refusal::new(NOT_ALLOWED);
        if is_link(name) {
            if let Some(error) = link_error(name) {
                return Err(Refusal::new(error));
            }
            let is_mail = name.trim_start().to_lowercase().starts_with("mailto:");
            let with = match app {
                None => None,
                Some(app) => {
                    let path = self
                        .running(app)
                        .filter(|path| !is_mail && self.workspace.is_browser(path));
                    Some(path.ok_or_else(not_allowed)?)
                }
            };
            let url = name.into();
            return Ok(Opening::Link { url, with });
        }
        let place = self
            .workspace
            .find(name)
            .ok_or_else(|| Refusal::new("open_not_found"))?;
        let is_allowed = match (&place, app) {
            (_, None) => true,
            (Place::App(path), Some(app)) => self.is_that(path, app),
            (Place::Folder(_), Some(_)) => false,
        };
        is_allowed.then_some(Opening::Place(place)).ok_or_else(not_allowed)
    }

    /// Where the app to act in runs from.
    fn running(&self, app: &Target) -> Option<PathBuf> {
        let process = self.process_of(app)?;
        let mut apps = self.desk.apps().into_iter();
        apps.find(|app| app.pid == process.pid)?.path
    }

    fn is_that(&self, path: &Path, app: &Target) -> bool {
        let is_its_name = |name: String| name.to_lowercase() == app.name.to_lowercase();
        self.running(app).is_some_and(|running| places::is_same(&running, path))
            || is_its_name(places::plain_name(path))
            || self.workspace.bundle_id(path).is_some_and(is_its_name)
    }
}
