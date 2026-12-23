//! A line that is there to send what is written has done so when that has left
//! its field.
//!
//! In some fields a Return begins a new line, a button can be off, and a page
//! can be too busy. Who only posts the key hears nothing of that.

use std::time::{Duration, Instant};

use freefall_lines::Deed;
use freefall_protocol::{Mode, NotDone};
use freefall_system::{Desk, Handle};

use super::Runner;
use crate::brake::Ticket;
use crate::echo::{app_of, letters};
use crate::order::{Action, Done, Order, Refusal, Scope};
use crate::plan::To;

const LOOK: Duration = Duration::from_millis(10);
/// An app may take that long to say what was just typed.
const SHOWS_WITHIN: Duration = Duration::from_millis(100);
const LEAVES_WITHIN: Duration = Duration::from_millis(700);
/// So many letters tell a text by its start. The field may still change its end.
const START: usize = 24;

struct Draft {
    field: Handle,
    start: String,
    /// The number of the one it is in.
    window: Option<u32>,
}

impl Runner {
    /// The same as `run`, for an order that is there to send what is written.
    pub fn run_to_send(&mut self, order: &Order, scope: &Scope, ticket: &Ticket) -> Result<Done, Refusal> {
        let brings_it = match order {
            Order::Act(Action::Type(_)) => true,
            Order::Use(it) => matches!(it.deed, Deed::Type(_)),
            _ => false,
        };
        if let (Order::Act(action), false) = (order, brings_it) {
            // Else the field is one in a window that the agent does not see.
            let made = self.make_way(action, scope, ticket);
            made.inspect_err(|_| drop(self.let_go()))?;
        }
        let before = (!brings_it).then(|| self.draft(order, scope, ticket)).flatten();
        let done = self.run(order, scope, ticket)?;
        let draft = match brings_it {
            true => self.draft(order, scope, ticket),
            false => before,
        };
        if draft.is_some_and(|draft| !draft.leaves(&*self.desk, ticket)) {
            self.let_go();
            return Err(Refusal::new(NotDone::StillThere).since(done.at));
        }
        Ok(done)
    }

    /// What the field has that gets the keys. `None`: nothing, or nobody may know.
    fn draft(&self, order: &Order, scope: &Scope, ticket: &Ticket) -> Option<Draft> {
        let only = scope.app.as_ref();
        let keys = match (scope.mode, order) {
            (Mode::DryRun | Mode::Guide, _) => To::Nowhere,
            (_, Order::Use(it)) => To::Process(it.element.pid()),
            (Mode::Background, Order::Act(action)) => To::Process(self.app_behind(only, action.place()).ok()?.pid),
            _ => match only {
                Some(app) => To::Process(self.process_of(app).ok()?.pid),
                None => To::System,
            },
        };
        let app = self.desk.elements(app_of(&*self.desk, keys)?);
        let (field, facts) = self.field_of(&app).filter(|(_, facts)| !facts.is_secret())?;
        let window = facts
            .area
            .and_then(|area| self.desk.window_of(app.pid(), area.center()));
        let window = window.map(|window| window.id);
        let until = Instant::now() + SHOWS_WITHIN;
        loop {
            let start: String = letters(&field.value()?).take(START).collect();
            if !start.is_empty() {
                return Some(Draft { field, start, window });
            }
            if Instant::now() >= until || !ticket.rest(LOOK) {
                return None;
            }
        }
    }
}

impl Draft {
    /// Whether it does in time. Nobody asks any more after a stop.
    fn leaves(&self, desk: &dyn Desk, ticket: &Ticket) -> bool {
        let until = Instant::now() + LEAVES_WITHIN;
        while self.is_there(desk) {
            if Instant::now() >= until {
                return false;
            }
            if !ticket.rest(LOOK) {
                break;
            }
        }
        true
    }

    /// A field that is gone or says nothing has nothing in it. When its window
    /// closes, as that of a mail does, it may go on saying what it held.
    fn is_there(&self, desk: &dyn Desk) -> bool {
        let is_open = |id| desk.windows().iter().any(|window| window.id == id);
        let value = self.field.value().unwrap_or_default();
        let mut shown = letters(&value);
        let says_it = self.start.chars().all(|letter| shown.next() == Some(letter));
        says_it && self.window.is_none_or(is_open)
    }
}
