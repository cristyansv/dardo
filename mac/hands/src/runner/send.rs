//! Events on their way out, one after the other. A stop, or an app that leaves
//! the front, ends them between two.

use std::time::{Duration, Instant};

use freefall_protocol::NotDone;
use freefall_system::{Handle, Process};

use super::Runner;
use crate::brake::Ticket;
use crate::echo;
use crate::order::{Action, Done, Refusal};
use crate::pace::Pace;
use crate::plan::{Event, Input, Route, To, plan};
use crate::unread::Sent;

const NOT_IN_FRONT: &str = "the shared app is not in front; keys would reach another app";

const OTHER_WINDOW: &str =
    "another window of that app has its keys, so nothing was typed; the user has to click into this one";

const LEFT_FRONT: &str = "the shared app left the front while typing; stopped and released held keys";

/// How long the app may take to come forward after a click.
const FORWARD: Duration = Duration::from_millis(500);

pub(super) const LOOK: Duration = Duration::from_millis(20);

impl Runner {
    pub(super) fn plan(&self, action: &Action) -> Vec<Event> {
        // Where the last event left it. The Mac takes a moment to say so.
        let pointer = self.held.pointer().unwrap_or_else(|| self.desk.pointer());
        plan(action, &self.held, pointer)
    }

    /// `front`: the app that has to be in front before anything is typed, and
    /// stay there.
    pub(super) fn send(
        &mut self,
        events: &[Event],
        route: Route,
        front: Option<Process>,
        ticket: &Ticket,
    ) -> Result<Done, Refusal> {
        if self.held.is_elsewhere(route) {
            return Err(Refusal::new(NotDone::TargetChanged));
        }
        let types = events.iter().any(|event| event.input.is_typed());
        if types && front.is_some_and(|app| !self.comes_forward(app, ticket)) {
            return Err(Refusal::saying(NotDone::TargetNotFront, NOT_IN_FRONT));
        }
        let terminal = types.then(|| echo::terminal(&*self.desk, route.keys)).flatten();
        let events = match terminal {
            Some(terminal) => terminal.takes(events),
            None => events.into(),
        };
        let terminal = terminal.map(|terminal| terminal.app);
        let at = Instant::now();
        if let Some(app) = terminal {
            self.echo.begins(&events, &*self.desk, app);
        }
        let since = |refused: Refusal| refused.since(at);
        let mut unread = false;
        // A shortcut goes out as a whole, or not at all.
        let first_key = events.iter().position(|event| matches!(event.input, Input::KeyDown(_)));
        for (n, event) in events.iter().enumerate() {
            if let Some(app) = terminal {
                let heard = self.echo.wait(&event.input, &*self.desk, app, ticket);
                heard.map_err(since)?;
                if first_key == Some(n)
                    && let Some(sent) = Sent::by(&events[n..], &*self.desk, app)?
                {
                    self.sent = Some(sent);
                    unread = true;
                }
            }
            self.send_one(event, route, front, ticket).map_err(since)?;
            self.echo.note(&event.input, terminal.is_some());
        }
        Ok(Done {
            unread,
            ..Done::since(at)
        })
    }

    fn send_one(
        &mut self,
        event: &Event,
        route: Route,
        front: Option<Process>,
        ticket: &Ticket,
    ) -> Result<(), Refusal> {
        let goes_on = match event.input {
            Input::Rest(time) => ticket.rest(time),
            Input::Taken => self.is_taken(ticket),
            _ => ticket.holds(),
        };
        if !goes_on {
            return Err(Refusal::new(NotDone::Interrupted));
        }
        if event.input.is_typed() && front.is_some_and(|app| !self.is_front(app)) {
            return Err(Refusal::saying(NotDone::TargetChanged, LEFT_FRONT));
        }
        let to = self.held.way(&event.input, route);
        self.poster.post(event, to)?;
        self.held.note(&event.input, to);
        self.pace.take_if(|_| self.held.pressed().is_none());
        Ok(())
    }

    /// The app that the button went down in has seen where the pointer is. Whether to go on.
    fn is_taken(&mut self, ticket: &Ticket) -> bool {
        let Some((at, to)) = self.held.pressed() else {
            return ticket.holds();
        };
        let desk = &*self.desk;
        let clicked = || desk.clicked(at).map(|window| window.pid);
        let pace = self.pace.get_or_insert_with(|| Pace::of(to, clicked));
        pace.wait(desk, ticket)
    }

    /// Keys for an app go to the window of it that has them, wherever the field
    /// is. They wait for that one, and go to no other.
    pub(super) fn is_in_reach(&self, field: &Handle, app: &Handle, ticket: &Ticket) -> Result<(), Refusal> {
        let window = field.element("AXWindow");
        let is_elsewhere = || {
            let has_keys = app.focused().and_then(|focused| focused.element("AXWindow"));
            // Not every app says.
            window
                .as_ref()
                .zip(has_keys)
                .is_some_and(|(window, other)| !window.is(&*other))
        };
        if is_so_within(FORWARD, ticket, || !is_elsewhere()) {
            return Ok(());
        }
        Err(match ticket.holds() {
            true => Refusal::saying(NotDone::NotInBackground, OTHER_WINDOW),
            false => Refusal::new(NotDone::Interrupted),
        })
    }

    pub(super) fn is_front(&self, app: Process) -> bool {
        self.desk.front().is_some_and(|front| front.pid == app.pid) && self.is_running(app)
    }

    pub(super) fn comes_forward(&self, app: Process, ticket: &Ticket) -> bool {
        is_so_within(FORWARD, ticket, || self.is_front(app))
    }
}

/// Whether it becomes so in time. Nobody waits any more after a stop.
pub(super) fn is_so_within(time: Duration, ticket: &Ticket, is_so: impl Fn() -> bool) -> bool {
    let until = Instant::now() + time;
    while !is_so() {
        if Instant::now() >= until || !ticket.rest(LOOK) {
            return false;
        }
    }
    true
}

/// Clicks are where the user sees them. Keys are for the app only.
pub(super) fn only_keys(app: Process) -> Route {
    Route {
        mouse: To::System,
        keys: To::Process(app.pid),
    }
}
