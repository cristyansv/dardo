//! Keys that close something have done so when it is gone. An app that is busy
//! with one cmd+w drops the next, and some ask before they close anything.

use std::time::{Duration, Instant};

use freefall_lines::apps::is_terminal;
use freefall_lines::keys::{Key, unside};
use freefall_protocol::{Mode, NotDone};
use freefall_system::{Attribute, Handle, Process};

use super::Runner;
use super::send::LOOK;
use crate::brake::Ticket;
use crate::order::{Action, Done, Order, Refusal, Scope};
use crate::tabs::tabs_in;

/// For an app to say what is open in it, before the keys go down.
const TELLS_WITHIN: Duration = Duration::from_millis(150);
const CLOSES_WITHIN: Duration = Duration::from_millis(1500);
/// Nobody can count what is in the window: it may have closed, and shows it only
/// in the picture.
const IS_GONE_WITHIN: Duration = Duration::from_millis(400);

/// What the keys are for, and how it was before them.
pub(super) struct Closing {
    app: Process,
    /// The whole app, and not what is in front in it.
    is_app: bool,
    /// The number of its front window.
    window: u32,
    is_terminal: bool,
    inside: Inside,
}

/// Of the front window of an app.
#[derive(Default)]
struct Inside {
    /// `None`: it has none, or does not tell.
    tabs: Option<usize>,
    title: String,
    /// The app waits there for an answer.
    asks: bool,
}

impl Runner {
    /// What the order is to close, if it is.
    pub(super) fn closing_of(&self, order: &Order, scope: &Scope) -> Option<Closing> {
        let Order::Act(Action::Press(keys)) = order else {
            return None;
        };
        let is_app = closes(keys)?;
        let app = match scope.mode {
            Mode::Background => self.app_behind(scope.app.as_ref(), None)?,
            Mode::Drive => self.desk.process(self.desk.front()?.pid)?,
            _ => return None,
        };
        if app.pid == std::process::id() as i32 {
            return None;
        }
        let bundle = self.desk.apps().into_iter().find(|one| one.pid == app.pid)?.bundle;
        let is_terminal = bundle.is_some_and(|bundle| is_terminal(&bundle));
        Some(Closing {
            app,
            is_app,
            window: *self.windows_of(app).first()?,
            is_terminal,
            inside: Inside::of(&self.desk.glance(app.pid), is_terminal),
        })
    }

    /// Waits until it has closed. The answer says since when that is so, or what
    /// is there instead.
    pub(super) fn sees_it_close(&self, closing: &Closing, done: Done, ticket: &Ticket) -> Result<Done, Refusal> {
        let Closing { app, inside: had, .. } = closing;
        let is_known = closing.is_app || had.tabs.is_some();
        let until = Instant::now() + if is_known { CLOSES_WITHIN } else { IS_GONE_WITHIN };
        let mut not_yet = done.at;
        loop {
            let now = Instant::now();
            if self.is_gone(closing) {
                break;
            }
            let has = Inside::of(&self.desk.glance(app.pid), closing.is_terminal);
            if has.asks && !had.asks {
                return Err(Refusal::new(NotDone::AsksFirst).since(done.at));
            }
            if !closing.is_app && had.lost_some_of(&has) {
                break;
            }
            if !ticket.rest(LOOK) || !is_known && now >= until {
                return Ok(done);
            }
            if now >= until {
                return Err(Refusal::new(NotDone::NotClosed).since(done.at));
            }
            not_yet = now;
        }
        Ok(Done { at: not_yet, ..done })
    }

    fn is_gone(
        &self,
        Closing {
            app, is_app, window, ..
        }: &Closing,
    ) -> bool {
        let windows = self.windows_of(*app);
        match is_app {
            true => windows.is_empty(),
            false => !windows.contains(window),
        }
    }

    /// The numbers of those that somebody sees, the front one first.
    fn windows_of(&self, app: Process) -> Vec<u32> {
        let windows = self.desk.windows().into_iter();
        let its_own = windows.filter(|window| window.pid == app.pid && window.is_ordinary());
        its_own.map(|window| window.id).collect()
    }
}

impl Inside {
    fn of(app: &Handle, is_terminal: bool) -> Inside {
        let front = app.element("AXFocusedWindow").or_else(|| app.element("AXMainWindow"));
        let Some(front) = front else {
            return Inside::default();
        };
        let until = Instant::now() + TELLS_WITHIN;
        let tabs = tabs_in(&front, until).len();
        let is_told = Instant::now() < until;
        Inside {
            tabs: match tabs {
                // Its bar comes with the second one.
                0 if is_terminal => Some(1),
                0 => None,
                tabs => Some(tabs),
            }
            .filter(|_| is_told),
            title: front.text("AXTitle").unwrap_or_default(),
            asks: asks(&front),
        }
    }

    /// Whether something in the window has closed since then. What has no tabs
    /// may have its name from what is open in it.
    fn lost_some_of(&self, now: &Inside) -> bool {
        match (self.tabs, now.tabs) {
            (Some(had), Some(has)) => has < had,
            (None, None) => now.title != self.title,
            _ => false,
        }
    }
}

/// The window is a question itself, or one hangs on it.
fn asks(window: &Handle) -> bool {
    let is_sheet = |element: &Handle| element.text("AXRole").as_deref() == Some("AXSheet");
    let is_dialog = || matches!(window.text("AXSubrole").as_deref(), Some("AXDialog" | "AXSystemDialog"));
    let is_modal = || matches!(window.get("AXModal"), Some(Attribute::Flag(true)));
    is_sheet(window) || is_dialog() || is_modal() || window.children().iter().any(is_sheet)
}

/// Whether it is the app that they close. `None`: they close nothing.
fn closes(keys: &[Key]) -> Option<bool> {
    let mut names: Vec<&str> = keys.iter().map(|key| unside(key)).collect();
    names.sort_unstable();
    match names[..] {
        ["cmd", "w"] | ["cmd", "shift", "w"] | ["cmd", "option", "w"] => Some(false),
        ["cmd", "q"] => Some(true),
        _ => None,
    }
}
