//! Going to a tab or a window by its name, whichever app has it.

use std::iter;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

use freefall_lines::quote;
use freefall_protocol::{Mode, NotDone};
use freefall_system::{App, Attribute, Handle, Process};

use super::open::SHOWS_WITHIN;
use super::send::LOOK;
use super::{Runner, no_app};
use crate::brake::Ticket;
use crate::called::{Fit, fit, plain};
use crate::order::{Done, Refusal, Scope, Target};
use crate::places::Place;
use crate::tabs::{AppWindow, Tab, tabs_in, windows_of};
use crate::workspace::Opening;

const NOT_THERE: &str = "it did not come to the front; look where it is and press it there";

/// How long an app may take to tell its windows and tabs.
const TELLS_WITHIN: Duration = Duration::from_millis(400);

/// How much later its last answer may come.
const LAST_ANSWER: Duration = Duration::from_millis(200);

/// The most names a model gets to choose from.
const NAMES: usize = 40;

/// The most letters of each.
const LETTERS: usize = 60;

/// What an app has open.
struct Open {
    app: App,
    windows: Vec<AppWindow>,
}

/// A tab, or a window by itself.
struct Goal<'a> {
    window: &'a Handle,
    name: &'a str,
    tab: Option<&'a Tab>,
}

impl Runner {
    pub(super) fn tab(&mut self, name: &str, scope: &Scope, ticket: &Ticket) -> Result<Done, Refusal> {
        let open = self.what_is_open(self.apps_by_use(scope.app.as_ref())?, name);
        if !ticket.holds() {
            return Err(Refusal::new(NotDone::Interrupted));
        }
        let (app, goal) = meant(name, &open).ok_or_else(|| there_is(&open))?;
        let asked = Instant::now();
        let mut done = Done::since(asked);
        if scope.mode == Mode::DryRun {
            return Ok(done);
        }
        let process = self.desk.process(app.pid).ok_or_else(no_app)?;
        let in_front = scope.mode == Mode::Drive;
        let is_taken = goal.show(in_front);
        if is_taken && in_front && !self.is_front(process) && ticket.holds() {
            let path = app
                .path
                .clone()
                .ok_or_else(|| Refusal::new(NotDone::OpenFailed).since(asked))?;
            // That it is there is seen before the Mac says so.
            let comes = self.workspace.open(&Opening::Place(Place::App(path)), true);
            comes.map_err(|refused| refused.since(asked))?;
        }
        let is_there = is_taken && self.comes_up(&goal, process, in_front, ticket, &mut done.at);
        if !ticket.holds() || !is_there {
            let refused = match ticket.holds() {
                true => Refusal::saying(NotDone::TabFailed, NOT_THERE),
                false => Refusal::new(NotDone::Interrupted),
            };
            return Err(refused.since(asked));
        }
        match in_front {
            true => done.opened = Some(app.name.clone()),
            // It stays behind, so nothing else says where the next keys go.
            false => self.app = Some(process),
        }
        Ok(done)
    }

    /// The app in front, then the others as they were used last: that is how
    /// their windows lie. Those that have none on the screens come at the end.
    fn apps_by_use(&self, only: Option<&Target>) -> Result<Vec<App>, Refusal> {
        let mut apps = self.desk.apps();
        if let Some(only) = only {
            let only = self.process_of(only).ok_or_else(no_app)?;
            apps.retain(|app| app.pid == only.pid);
            return Ok(apps);
        }
        let ordinary = self.desk.windows().into_iter().filter(|window| window.layer == 0);
        let front = self.desk.front().map(|app| app.pid);
        let used: Vec<i32> = front.into_iter().chain(ordinary.map(|window| window.pid)).collect();
        let place = |app: &App| used.iter().position(|pid| *pid == app.pid);
        let own = std::process::id() as i32;
        apps.retain(|app| app.pid != own && (app.in_dock || place(app).is_some()));
        apps.sort_by_key(|app| place(app).unwrap_or(usize::MAX));
        Ok(apps)
    }

    /// All apps are asked at once. Nobody waits for the others when one has a
    /// name that none of theirs can beat, and an app that hangs has nothing.
    fn what_is_open(&self, apps: Vec<App>, wanted: &str) -> Vec<Open> {
        let until = Instant::now() + TELLS_WITHIN;
        let (told, heard) = channel();
        for (i, app) in apps.iter().enumerate() {
            let (app, told) = (self.desk.glance(app.pid), told.clone());
            // Nobody listens any more when it takes too long.
            thread::spawn(move || told.send((i, windows_of(&app, until))));
        }
        drop(told);
        let mut known: Vec<Option<Vec<AppWindow>>> = apps.iter().map(|_| None).collect();
        let left = || (until + LAST_ANSWER).saturating_duration_since(Instant::now());
        while let Ok((i, windows)) = heard.recv_timeout(left()) {
            known[i] = Some(windows);
            let first = iter::zip(&apps, &known).map_while(|(app, windows)| Some((app, windows.as_ref()?)));
            let mut names = first
                .flat_map(|(app, windows)| goals(app, windows))
                .map(|goal| goal.name);
            if names.any(|name| fit(wanted, name) == Some(Fit::BEST)) {
                break;
            }
        }
        let known = known.into_iter().map(Option::unwrap_or_default);
        iter::zip(apps, known)
            .map(|(app, windows)| Open { app, windows })
            .collect()
    }

    /// Whether it shows in time. `not_yet` is then the last moment when it did
    /// not, so that no older picture is taken for it.
    fn comes_up(&self, goal: &Goal, app: Process, in_front: bool, ticket: &Ticket, not_yet: &mut Instant) -> bool {
        let (elements, until) = (self.desk.glance(app.pid), Instant::now() + SHOWS_WITHIN);
        loop {
            let now = Instant::now();
            if (!in_front || self.is_front(app)) && goal.is_shown(&elements, until) {
                return true;
            }
            if now >= until || !ticket.rest(LOOK) {
                return false;
            }
            *not_yet = now;
        }
    }
}

impl Goal<'_> {
    /// Whether the app took it. The window comes first: when each tab is a
    /// window of its own, that one is of the tab that was on, and would bring it
    /// back.
    fn show(&self, in_front: bool) -> bool {
        if let Some(Attribute::Flag(true)) = self.window.get("AXMinimized") {
            self.window.set("AXMinimized", Attribute::Flag(false));
        }
        self.window.set("AXMain", Attribute::Flag(true));
        if in_front {
            self.window.perform("AXRaise");
        }
        let tab = self.tab.filter(|tab| tab.is_on != Some(true));
        tab.is_none_or(|tab| tab.button.perform("AXPress"))
    }

    /// The main window of its app is that one, or has that tab on.
    fn is_shown(&self, app: &Handle, until: Instant) -> bool {
        let main = app.element("AXMainWindow").or_else(|| app.element("AXFocusedWindow"));
        let Some(main) = main else { return false };
        let Some(tab) = self.tab else {
            return main.is(&**self.window);
        };
        // The bar can be another now, as that of another window.
        let is_it = |now: &Tab| now.button.is(&*tab.button) || plain(&now.name) == plain(&tab.name);
        let mut tabs = tabs_in(&main, until).into_iter();
        tabs.any(|now| now.is_on != Some(false) && is_it(&now))
    }
}

/// Of those that fit equally well it is the one that was used last.
fn meant<'a>(wanted: &str, open: &'a [Open]) -> Option<(&'a App, Goal<'a>)> {
    let goals = open
        .iter()
        .flat_map(|Open { app, windows }| goals(app, windows).map(move |goal| (app, goal)));
    let fitting = goals.filter_map(|(app, goal)| Some((fit(wanted, goal.name)?, app, goal)));
    let (_, app, goal) = fitting.min_by_key(|(fit, ..)| *fit)?;
    Some((app, goal))
}

/// As they were used last, as far as can be known: of a window the tab that is
/// on. The windows come after the tabs, since most are called as one in them,
/// and then the front one as that of its app: few have its name.
fn goals<'a>(app: &'a App, windows: &'a [AppWindow]) -> impl Iterator<Item = Goal<'a>> {
    let tabs = windows.iter().flat_map(|AppWindow { window, tabs, .. }| {
        let (on, off): (Vec<&Tab>, Vec<&Tab>) = tabs.iter().partition(|tab| tab.is_on == Some(true));
        let tabs = on.into_iter().chain(off);
        tabs.map(move |tab| Goal {
            window,
            name: &tab.name,
            tab: Some(tab),
        })
    });
    let by_itself = |AppWindow { window, .. }: &'a AppWindow, name: &'a str| Goal {
        window,
        name,
        tab: None,
    };
    let own = windows.iter().map(move |window| by_itself(window, &window.name));
    let of_the_app = windows.first().map(|window| by_itself(window, &app.name));
    tabs.chain(own).chain(of_the_app)
}

/// Nobody has the name. It says what a model can choose from: of every app some.
fn there_is(open: &[Open]) -> Refusal {
    let named = open.iter().map(|Open { app, windows }| (&*app.name, names(windows)));
    let named: Vec<_> = named.filter(|(_, names)| !names.is_empty()).take(NAMES).collect();
    let told = |most: usize| named.iter().map(|(_, names)| names.len().min(most)).sum::<usize>();
    let most = (1..=NAMES).rev().find(|most| told(*most) <= NAMES).unwrap_or(1);
    let apps = named.iter().map(|(app, names)| {
        let quoted: Vec<String> = names.iter().take(most).map(|name| quote(&shortened(name))).collect();
        let more = match names.len().saturating_sub(most) {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        format!("{app}: {}{more}", quoted.join(", "))
    });
    match apps.collect::<Vec<_>>().join("; ") {
        none if none.is_empty() => Refusal::new(NotDone::NoTab),
        names => Refusal::saying(NotDone::NoTab, names),
    }
}

/// Each once: of a window its tabs, or its own when it has none.
fn names(windows: &[AppWindow]) -> Vec<&str> {
    let mut names = Vec::new();
    for window in windows {
        let own = window.tabs.is_empty().then_some(&*window.name);
        for name in window.tabs.iter().map(|tab| &*tab.name).chain(own) {
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

fn shortened(name: &str) -> String {
    match name.char_indices().nth(LETTERS) {
        None => name.into(),
        Some(_) => name.chars().take(LETTERS - 1).chain(['…']).collect(),
    }
}
