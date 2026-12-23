//! Going to a tab or a window by its name, whichever app has it, and to a tab of
//! the terminal by its number.

use std::time::Instant;

use freefall_lines::apps::is_terminal;
use freefall_lines::called::{Fit, fit, plain};
use freefall_lines::{Nth, Tab as Wanted, quote};
use freefall_protocol::{Mode, NotDone};
use freefall_system::{App, Attribute, Handle, Process};

use super::open::SHOWS_WITHIN;
use super::send::LOOK;
use super::{Runner, no_app};
use crate::brake::Ticket;
use crate::open_now::{Goal, Open, apps_by_use, goals, names, what_is_open};
use crate::order::{Done, Refusal, Scope};
use crate::tabs::{Tab, tabs_in};

const NOT_THERE: &str = "it did not come to the front; look where it is and press it there";

/// The most names a model gets to choose from.
const NAMES: usize = 40;

/// The most letters of each.
const LETTERS: usize = 60;

impl Runner {
    pub(super) fn tab(&mut self, wanted: &Wanted, scope: &Scope, ticket: &Ticket) -> Result<Done, Refusal> {
        let only = scope.app.as_ref();
        let only = only.map(|app| self.process_of(app)).transpose()?;
        let mut apps = apps_by_use(&*self.desk, only.map(|app| app.pid));
        if let Wanted::OfTheTerminal(_) = wanted {
            apps.retain(|app| app.bundle.as_deref().is_some_and(is_terminal));
            apps.truncate(1);
        }
        let is_it = |open: &str| matches!(wanted, Wanted::Named(name) if fit(name, open) == Some(Fit::BEST));
        let open = what_is_open(&*self.desk, apps, is_it);
        if !ticket.holds() {
            return Err(Refusal::new(NotDone::Interrupted));
        }
        let (app, goal) = match wanted {
            Wanted::Named(name) => meant(name, &open).ok_or_else(|| there_is(&open)),
            Wanted::OfTheTerminal(nth) => at_place(*nth, open.first()),
        }?;
        let asked = Instant::now();
        let mut done = Done::since(asked);
        if scope.mode == Mode::DryRun {
            return Ok(done);
        }
        let process = self.desk.process(app.pid).ok_or_else(no_app)?;
        let in_front = scope.mode == Mode::Drive;
        let is_taken = goal.show(in_front);
        if is_taken && in_front && !self.is_front(process) && ticket.holds() {
            self.call_forward(app).map_err(|refused| refused.since(asked))?;
        }
        let is_there = is_taken && self.comes_up(&goal, process, in_front, ticket, &mut done.at);
        if !ticket.holds() || !is_there {
            let refused = match ticket.holds() {
                true => Refusal::saying(NotDone::TabFailed, NOT_THERE),
                false => Refusal::new(NotDone::Interrupted),
            };
            return Err(refused.since(asked));
        }
        done.stayed_behind = !in_front && !self.is_front(process);
        match in_front {
            true => done.opened = Some(app.name.clone()),
            // It stays behind, so nothing else says where the next keys go.
            false => self.app = Some(process),
        }
        Ok(done)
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
        let is_it = |place: usize, now: &Tab| match self.place {
            Some(wanted) => place == wanted,
            None => now.button.is(&*tab.button) || plain(&now.name) == plain(&tab.name),
        };
        let mut tabs = tabs_in(&main, until).into_iter().enumerate();
        tabs.any(|(place, now)| now.is_on != Some(false) && is_it(place, &now))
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

/// The tab at that place of the front window. A window without a bar has one.
fn at_place(nth: Nth, terminal: Option<&Open>) -> Result<(&App, Goal<'_>), Refusal> {
    let none = |why: String| Refusal::saying(NotDone::NoTab, &why);
    let front = terminal.and_then(|Open { app, windows }| Some((app, windows.first()?)));
    let (app, front) = front.ok_or_else(|| none("no terminal has a window".into()))?;
    let counted = match nth {
        Nth::At(nth) => usize::from(nth),
        Nth::Last => front.tabs.len(),
    };
    let place = counted.saturating_sub(1);
    let tab = front.tabs.get(place);
    if tab.is_none() && (place > 0 || !front.tabs.is_empty()) {
        return Err(none(match front.tabs.len() {
            0 => format!("{} does not tell its tabs; press cmd+{nth} there may do it", app.name),
            all => format!("{} has {all} tabs", app.name),
        }));
    }
    let goal = Goal {
        window: &front.window,
        name: &front.name,
        tab,
        place: tab.map(|_| place),
    };
    Ok((app, goal))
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

fn shortened(name: &str) -> String {
    match name.char_indices().nth(LETTERS) {
        None => name.into(),
        Some(_) => name.chars().take(LETTERS - 1).chain(['…']).collect(),
    }
}
