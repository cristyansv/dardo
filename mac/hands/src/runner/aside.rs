//! The agent means what it sees, and Freefall's own windows are in none of its
//! pictures. One that has the keys, or lies where a line clicks, steps aside.
//!
//! The settings were in front once when somebody dictated a message for their
//! terminal: it was typed into them, and the agent said that it was sent.

use freefall_protocol::{Mode, NotDone};
use freefall_system::{App, Point};

use super::open::SHOWS_WITHIN;
use super::send::is_so_within;
use super::{Runner, no_app};
use crate::brake::Ticket;
use crate::echo::app_of;
use crate::frames::Focus;
use crate::order::{Action, Refusal, Scope};
use crate::plan::{Event, To};
use crate::{aim, chords};

pub(super) const IN_THE_WAY: &str = "a window of Freefall itself, which no picture shows, is in the way, and no app \
                                     under it came to the front; open the app first, or tell the user to close that \
                                     window";

impl Runner {
    /// Before the action goes out, and before anybody asks the app in front
    /// about it.
    pub(super) fn make_way(&mut self, action: &Action, scope: &Scope, ticket: &Ticket) -> Result<(), Refusal> {
        if scope.mode != Mode::Drive || scope.sees_itself || !ticket.holds() {
            return Ok(());
        }
        let only = match &scope.app {
            Some(app) => Some(self.process_of(app).ok_or_else(no_app)?.pid),
            None => None,
        };
        let events = self.plan(action);
        self.stepped_aside |= self.gets_the_keys(&events, only, ticket)? || self.is_uncovered(&events, only, ticket)?;
        Ok(())
    }

    /// The app under them is in front then. `only`: all of it is for that app.
    fn gets_the_keys(&self, events: &[Event], only: Option<i32>, ticket: &Ticket) -> Result<bool, Refusal> {
        let own = std::process::id() as i32;
        if !chords::is_for_the_app_seen(events, &self.held) || !self.loses_the_keys(own) {
            return Ok(false);
        }
        // Nothing moves for what is never sent.
        chords::check(events, &self.held, only.is_some())?;
        let under = self.desk.app_under(own);
        let under = under.filter(|app| only.is_none_or(|only| only == app.pid));
        let under = under.ok_or_else(|| in_the_way(ticket))?;
        self.frames.step_aside();
        match self.brings_forward(&under, ticket) {
            true => Ok(true),
            false => Err(in_the_way(ticket)),
        }
    }

    /// What lies under them takes the click then.
    fn is_uncovered(&self, events: &[Event], only: Option<i32>, ticket: &Ticket) -> Result<bool, Refusal> {
        let own = std::process::id() as i32;
        let is_ours = |place| {
            let there = self.desk.clicked(place);
            there.is_some_and(|window| window.pid == own && window.is_ordinary())
        };
        let places = aim::presses(events);
        let covered: Vec<Point> = places.iter().copied().filter(|place| is_ours(*place)).collect();
        if covered.is_empty() {
            return Ok(false);
        }
        // Behind all others they still lie over the bare desktop.
        let is_bare = |place: &Point| self.desk.app_at(*place, own).is_none();
        if covered.iter().any(is_bare) {
            return Err(in_the_way(ticket));
        }
        self.frames.step_aside();
        if !is_so_within(SHOWS_WITHIN, ticket, || !covered.iter().any(|place| is_ours(*place))) {
            return Err(in_the_way(ticket));
        }
        // The first click on an app that is not in front often only brings it
        // there, and the agent believes that it is.
        if self.has_in_front(own) {
            let first = self.desk.app_at(places[0], own);
            let first = first.filter(|app| only.is_none_or(|only| only == *app));
            if let Some(app) = self.desk.apps().into_iter().find(|app| Some(app.pid) == first) {
                self.brings_forward(&app, ticket);
            }
        }
        Ok(true)
    }

    /// Freefall itself has them, and nothing of it takes what is typed.
    fn loses_the_keys(&self, own: i32) -> bool {
        self.has_in_front(own)
            && app_of(&*self.desk, To::System) == Some(own)
            && match self.frames.focus() {
                Focus::Window => true,
                // Not when nobody can say so: a search over all apps may have them.
                Focus::Nothing => self.desk.typing() == Ok(Some(own)),
                Focus::Field | Focus::Elsewhere => false,
            }
    }

    fn has_in_front(&self, app: i32) -> bool {
        self.desk.front().is_some_and(|front| front.pid == app)
    }

    /// Whether what is typed goes there in time. The Mac may say that an app is
    /// in front before it says that it has the keys.
    fn brings_forward(&self, app: &App, ticket: &Ticket) -> bool {
        let has_the_keys = || app_of(&*self.desk, To::System) == Some(app.pid);
        self.desk.process(app.pid).is_some_and(|process| {
            self.call_forward(app).is_ok()
                && is_so_within(SHOWS_WITHIN, ticket, || self.is_front(process) && has_the_keys())
        })
    }
}

/// Unless the user stopped it.
fn in_the_way(ticket: &Ticket) -> Refusal {
    match ticket.holds() {
        true => Refusal::saying(NotDone::TargetNotFront, IN_THE_WAY),
        false => Refusal::new(NotDone::Interrupted),
    }
}
