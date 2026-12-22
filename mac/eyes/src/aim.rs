//! Keeps the camera on what the pictures should show, while windows move,
//! displays change and Freefall's own windows come and go.

use std::process;
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_system::{App, Desk, OwnWindows, Process, Rect};

use crate::audience::End;
use crate::camera::{Camera, Live, Refused};
use crate::pixels::windows_in;
use crate::plan::{Subject, View, display_of, windows_of};
use crate::seen::Sight;

/// From one change to the next while there is always another one: each costs
/// pictures.
pub(crate) const PAUSE: Duration = Duration::from_secs(1);
/// A window that stays where it is for so long has arrived. One that opens
/// grows until then.
const RESTS: Duration = Duration::from_millis(40);

pub(crate) struct Aim<C> {
    sight: Sight,
    longest: u32,
    desk: Arc<dyn Desk>,
    own: OwnWindows,
    camera: C,
    shown: Option<Shown>,
}

struct Shown {
    view: View,
    /// This run of the app, and no other one with its id.
    app: Option<Process>,
    /// `None`: the camera could not follow, and nobody knows what it shows.
    live: Option<Live>,
    /// When it was last told what to show.
    told: Instant,
    moving: Option<Moving>,
}

/// The windows of the app are not where the camera looks.
struct Moving {
    to: View,
    /// Since when they are there.
    there: Instant,
    /// Since when they are on their way.
    since: Instant,
}

impl Moving {
    fn on(before: Option<Moving>, to: &View, now: Instant) -> Moving {
        let since = before.as_ref().map_or(now, |before| before.since);
        let same = before.filter(|before| before.to == *to);
        Moving {
            to: to.clone(),
            there: same.map_or(now, |same| same.there),
            since,
        }
    }

    /// When to look there: they have arrived by then, or it takes too long.
    fn ends(&self) -> Instant {
        (self.there + RESTS).min(self.since + PAUSE)
    }
}

pub(crate) enum Start {
    Screen,
    App(App, Process),
    /// The app has no window yet.
    Nothing,
}

pub(crate) enum Aimed {
    /// Pictures show this.
    At(Target),
    /// They will: those taken so far do not.
    Soon,
    /// It is too early to change them again.
    Later,
    /// The camera did not take it.
    Refused,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Target {
    pub view: View,
    pub app: Option<Process>,
    /// Those of the app. `None`: everything on the display may be seen.
    pub windows: Option<Vec<Rect>>,
    /// Older pictures can be of something else.
    pub since: Instant,
}

impl Target {
    /// No window of the app is there to see.
    pub fn is_empty(&self) -> bool {
        let windows = self.windows.as_ref();
        windows.is_some_and(|windows| windows_in(windows, self.view.mapping).is_empty())
    }
}

impl<C: Camera> Aim<C> {
    pub fn new(sight: Sight, longest: u32, desk: Arc<dyn Desk>, own: OwnWindows, camera: C) -> Aim<C> {
        Aim {
            sight,
            longest,
            desk,
            own,
            camera,
            shown: None,
        }
    }

    pub fn is_set(&self) -> bool {
        self.shown.is_some()
    }

    #[cfg(test)]
    pub fn camera(&mut self) -> &mut C {
        &mut self.camera
    }

    /// One picture of what is shown, whatever the stream does.
    pub fn snap(&mut self, now: Instant) {
        self.camera.snap(now);
    }

    /// Looks for what to show, and shows it.
    pub fn find(&mut self, now: Instant) -> Result<Start, Refused> {
        let (view, app) = match (&self.sight, self.target()) {
            (_, Some(target)) => target,
            (Sight::App(_), None) => return Ok(Start::Nothing),
            (Sight::Screen(_), None) => return Err(Refused::Gone),
        };
        let live = match self.camera.show(&view) {
            Ok(live) => live,
            // Its window closed just now.
            Err(Refused::Gone) if app.is_some() => return Ok(Start::Nothing),
            Err(why) => return Err(why),
        };
        self.shown = Some(Shown {
            view,
            app: app.as_ref().map(|(_, process)| *process),
            live: Some(live),
            told: now,
            moving: None,
        });
        Ok(app.map_or(Start::Screen, |(app, process)| Start::App(app, process)))
    }

    fn target(&self) -> Option<(View, Option<(App, Process)>)> {
        let displays = self.desk.displays();
        let main = displays.first().copied();
        match &self.sight {
            Sight::Screen(id) => {
                let wanted = |id| displays.iter().find(|display| display.id == id).copied();
                let display = id.map_or(main, wanted)?;
                Some((View::of_screen(display, self.own.drawings(), self.longest), None))
            }
            Sight::App(name) => {
                let app = match process_id(name) {
                    Some(pid) => self.desk.apps().into_iter().find(|app| app.pid == pid),
                    None => self.desk.app(name),
                }?;
                let process = self.desk.process(app.pid)?;
                let windows = windows_of(app.pid, &self.desk.windows());
                let display = display_of(&windows, &displays).or(main)?;
                let view = View::of_app(app.pid, &windows, display, self.longest)?;
                Some((view, Some((app, process))))
            }
        }
    }

    /// When to follow again: no picture tells that a window has arrived.
    pub fn due(&self) -> Option<Instant> {
        self.shown.as_ref()?.moving.as_ref().map(Moving::ends)
    }

    /// Points the camera anew when it has to.
    pub fn follow(&mut self, now: Instant) -> Result<Aimed, End> {
        self.app_runs()?;
        let Some(shown) = &mut self.shown else {
            return Ok(Aimed::Later);
        };
        let before = shown.moving.take();
        let displays = self.desk.displays();
        if displays.is_empty() {
            // They are asleep, and wake up as they were.
            return Ok(Aimed::Later);
        }
        let (wanted, windows) = match shown.app {
            Some(app) => {
                let windows = windows_of(app.pid, &self.desk.windows());
                let view = shown.view.follow(app.pid, &windows, &displays, self.longest);
                (view, Some(windows))
            }
            None => {
                let same = displays.iter().find(|display| display.id == shown.view.display.id);
                let display = *same.ok_or(Refused::Gone)?;
                (View::of_screen(display, self.own.drawings(), self.longest), None)
            }
        };
        let hides_us = shown.live.is_some_and(|live| live.hides_us) || !shows_us(&wanted, &*self.desk);
        // Of the same thing, though maybe not all of it.
        let is_fine = |_: &Live| hides_us && wanted.of == shown.view.of && wanted.display == shown.view.display;
        if let Some(live) = shown.live.filter(is_fine) {
            if wanted != shown.view {
                shown.moving = Some(Moving::on(before, &wanted, now)).filter(|moving| now < moving.ends());
            }
            if wanted == shown.view || shown.moving.is_some() {
                return Ok(Aimed::At(Target {
                    view: shown.view.clone(),
                    app: shown.app,
                    windows,
                    since: live.since,
                }));
            }
        } else if now < shown.told + PAUSE {
            return Ok(Aimed::Later);
        }
        shown.told = now;
        shown.live = match self.camera.show(&wanted) {
            Ok(live) => Some(live),
            Err(Refused::NotAllowed) => return Err(Refused::NotAllowed.into()),
            Err(Refused::Gone | Refused::Failed) => None,
        };
        if shown.live.is_none() {
            return Ok(Aimed::Refused);
        }
        shown.view = wanted;
        Ok(Aimed::Soon)
    }

    pub fn app_runs(&self) -> Result<(), End> {
        let app = self.shown.as_ref().and_then(|shown| shown.app);
        if app.is_none_or(|app| self.desk.process(app.pid) == Some(app)) {
            return Ok(());
        }
        // Its name can be found again. Its process id would be somebody else.
        let is_by_name = matches!(&self.sight, Sight::App(name) if process_id(name).is_none());
        Err(End::lost("capture stopped: the target app exited", is_by_name))
    }
}

fn process_id(name: &str) -> Option<i32> {
    name.parse().ok()
}

/// Whether a window of Freefall itself is open that this view should not have.
fn shows_us(view: &View, desk: &dyn Desk) -> bool {
    let Subject::Screen { but_show } = &view.of else {
        return false;
    };
    let us = process::id() as i32;
    let windows = desk.windows();
    windows
        .iter()
        .any(|window| window.pid == us && !but_show.contains(&window.id))
}
