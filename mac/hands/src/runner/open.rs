//! Opening an app, a folder or a link. It is done once the app can be used:
//! until then a picture shows what was there before, and keys go astray.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use freefall_lines::links::{is_link, link_error};
use freefall_lines::quote;
use freefall_protocol::{Mode, NotDone};
use freefall_system::{Process, Window};

use super::Runner;
use super::send::LOOK;
use crate::brake::Ticket;
use crate::order::{Done, Refusal, Scope, Target};
use crate::pages::Page;
use crate::places::{self, Place};
use crate::workspace::{Opened, Opening};

/// How long the Mac may take to say that something opens.
const PATIENCE: Duration = Duration::from_secs(5);

/// How long an app may take to show a window. Some have none.
pub(super) const SHOWS_WITHIN: Duration = Duration::from_secs(1);

/// The same for one that has just started.
const STARTS_WITHIN: Duration = Duration::from_secs(5);

impl Runner {
    pub(super) fn open(&mut self, name: &str, scope: &Scope, ticket: &Ticket) -> Result<Done, Refusal> {
        let opening = self.resolve(name, scope.app.as_ref())?;
        let asked = Instant::now();
        let mut done = Done::since(asked);
        if scope.mode == Mode::DryRun {
            return Ok(done);
        }
        let is_drive = scope.mode == Mode::Drive;
        let running = self.desk.apps();
        let opened = answer(&self.workspace.open(&opening, is_drive)?, ticket)?;
        let app = self.desk.process(opened.pid);
        let starts = opened.in_dock && !running.iter().any(|app| app.pid == opened.pid);
        let patience = if starts { STARTS_WITHIN } else { SHOWS_WITHIN };
        let page = match &opening {
            Opening::Place(Place::Page(page)) => Some(page),
            _ => None,
        };
        if let Some(not_yet) = app.and_then(|app| self.shows_up(app, page, is_drive, patience, ticket)) {
            done.at = not_yet;
        }
        if ticket.holds() && page.is_some_and(|page| self.shows_another(opened.pid, page)) {
            return Err(Refusal::new(NotDone::OpenNotFound).since(asked));
        }
        match opening {
            Opening::Place(Place::App(_) | Place::Page(_)) if is_drive => done.opened = Some(opened.name),
            // A folder is shown, and nobody types into it.
            Opening::Place(Place::Folder(_)) => {}
            // It stays behind, so nothing else says where the next keys go.
            _ if !is_drive => self.app = app,
            _ => {}
        }
        Ok(done)
    }

    /// The app that a line would open by this name. Nothing opens.
    pub fn finds(&self, name: &str, scope: &Scope) -> Option<String> {
        match self.resolve(name, scope.app.as_ref()).ok()? {
            Opening::Place(Place::App(path)) => Some(places::plain_name(&path)),
            _ => None,
        }
    }

    /// Waits until the app can be used: it has a window, shows the page and,
    /// where it comes to the front, has the keys. The last moment it could not,
    /// so no older picture shows it. `None`: it always could, or it does not get
    /// that far.
    fn shows_up(
        &self,
        app: Process,
        page: Option<&Page>,
        in_front: bool,
        patience: Duration,
        ticket: &Ticket,
    ) -> Option<Instant> {
        let until = Instant::now() + patience;
        let mut not_yet = None;
        loop {
            let now = Instant::now();
            let is_there = (!in_front || self.is_front(app)) && self.has_window(app);
            if is_there && page.is_none_or(|page| self.shows(app.pid, page)) {
                return not_yet;
            }
            if now >= until || !self.is_running(app) || !ticket.rest(LOOK) {
                return None;
            }
            not_yet = Some(now);
        }
    }

    /// One that somebody sees. Many apps keep others of a single point.
    fn has_window(&self, app: Process) -> bool {
        let is_seen = |window: &Window| window.alpha > 0.0 && window.area.w > 1.0 && window.area.h > 1.0;
        let mut windows = self.desk.windows().into_iter();
        windows.any(|window| window.pid == app.pid && window.layer == 0 && is_seen(&window))
    }

    /// The settings call their window as the page in it.
    fn shows(&self, settings: i32, page: &Page) -> bool {
        let mut titles = self.titles(settings);
        titles.any(|title| page.is_called(&title))
    }

    /// Not every Mac has every page. A title that is no page says nothing: the
    /// one for the account may be called as the user.
    fn shows_another(&self, settings: i32, page: &Page) -> bool {
        let is_another = |title: String| {
            let named = self.workspace.find(&format!("{title} settings"));
            matches!(named, Some(Place::Page(named)) if named != *page)
        };
        !self.shows(settings, page) && self.titles(settings).any(is_another)
    }

    fn titles(&self, app: i32) -> impl Iterator<Item = String> {
        let windows = self.desk.glance(app).windows().into_iter();
        windows.filter_map(|window| window.text("AXTitle"))
    }

    /// With an app to act in, only that app opens, and links in it.
    fn resolve(&self, name: &str, app: Option<&Target>) -> Result<Opening, Refusal> {
        let not_allowed = || Refusal::new(NotDone::OffTargetApp);
        if is_link(name) {
            if let Some(error) = link_error(name) {
                return Err(Refusal::told(error));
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
        let place = self.workspace.find(name);
        let place = place.ok_or_else(|| self.not_found(name, app))?;
        let is_allowed = match (&place, app) {
            (_, None) => true,
            (Place::App(path), Some(app)) => self.is_that(path, app),
            (Place::Page(_), Some(app)) => self.is_that(Path::new(places::SETTINGS), app),
            (Place::Folder(_), Some(_)) => false,
        };
        is_allowed.then_some(Opening::Place(place)).ok_or_else(not_allowed)
    }

    /// With what a model can choose from, and so that it does not take that for
    /// what is missing. One that may use a single app hears of no other.
    fn not_found(&self, name: &str, app: Option<&Target>) -> Refusal {
        let like = match app {
            Some(_) => vec![],
            None => self.workspace.like(name),
        };
        if like.is_empty() {
            return Refusal::new(NotDone::OpenNotFound);
        }
        let names: Vec<_> = like.iter().map(|name| quote(name)).collect();
        let has = format_args!("but this computer has {}", names.join(", "));
        Refusal::saying(NotDone::OpenNotFound, has)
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

/// What the Mac says about it.
fn answer(opened: &Receiver<Option<Opened>>, ticket: &Ticket) -> Result<Opened, Refusal> {
    let asked = Instant::now();
    let may_still_open = |why| Err(Refusal::new(why).since(asked));
    loop {
        match opened.recv_timeout(LOOK) {
            Ok(Some(opened)) => return Ok(opened),
            Ok(None) | Err(RecvTimeoutError::Disconnected) => return Err(Refusal::new(NotDone::OpenFailed)),
            Err(RecvTimeoutError::Timeout) if !ticket.holds() => return may_still_open(NotDone::Interrupted),
            Err(RecvTimeoutError::Timeout) if asked.elapsed() >= PATIENCE => {
                return may_still_open(NotDone::OpenTimeout);
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}
