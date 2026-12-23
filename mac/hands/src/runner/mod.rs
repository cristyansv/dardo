//! Does an order the way its mode allows, and leaves nothing down when it
//! cannot.

mod act;
mod answer;
mod apps;
mod aside;
mod cancels;
mod closes;
mod draft;
mod element;
mod menu;
mod moves;
mod open;
mod scroll;
mod send;
mod shortcut;
mod tab;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Instant;

use freefall_protocol::{Mode, NotDone};
use freefall_system::{Desk, Handle, OwnWindows, Process};

use crate::brake::Ticket;
use crate::echo::Echo;
use crate::field::Selection;
use crate::frames::Frames;
use crate::order::{Action, Done, Order, Refusal, Scope};
use crate::pace::Pace;
use crate::plan::{Held, Route, To};
use crate::poster::Poster;
use crate::unread::Sent;
use crate::workspace::Workspace;

const GUIDE: &str = "Guide never acts; point, circle or say instead";

const NO_PICTURE: &str = "copy came without a picture";

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

const LARGEST_PICTURE: usize = 12 * 1024 * 1024;

pub struct Runner {
    desk: Arc<dyn Desk>,
    own: OwnWindows,
    poster: Box<dyn Poster>,
    workspace: Box<dyn Workspace>,
    frames: Box<dyn Frames>,
    held: Held,
    /// For as long as a button is down.
    pace: Option<Pace>,
    /// The app behind the others that the last line went to. The next one
    /// goes there too when it does not say where.
    app: Option<Process>,
    /// The field that the last click put the caret in, until a line may have
    /// moved it.
    field: Option<Handle>,
    /// For the next line only.
    selection: Option<Selection>,
    /// A window of Freefall itself did, for this line.
    stepped_aside: bool,
    /// When a line last moved a page.
    scrolled: Option<Instant>,
    echo: Echo,
    /// What a line sent last to a program in a terminal.
    sent: Option<Sent>,
}

impl Runner {
    pub fn new(
        desk: Arc<dyn Desk>,
        own: OwnWindows,
        poster: Box<dyn Poster>,
        workspace: Box<dyn Workspace>,
        frames: Box<dyn Frames>,
    ) -> Runner {
        Runner {
            desk,
            own,
            poster,
            workspace,
            frames,
            held: Held::default(),
            pace: None,
            app: None,
            field: None,
            selection: None,
            stepped_aside: false,
            scrolled: None,
            echo: Echo::default(),
            sent: None,
        }
    }

    pub fn run(&mut self, order: &Order, scope: &Scope, ticket: &Ticket) -> Result<Done, Refusal> {
        let selection = self.selection.take();
        if !leaves_the_caret(order) {
            self.field = None;
        }
        let menu = self.menu_of(order, scope);
        let (closing, moving) = (self.closing_of(order, scope), self.moving_of(order, scope));
        let done = match order {
            _ if scope.mode == Mode::Guide => Err(Refusal::saying(NotDone::GuideMode, GUIDE)),
            _ if !ticket.holds() => Err(Refusal::new(NotDone::Interrupted)),
            Order::Act(action) => self.act(action, scope, selection, ticket),
            Order::Use(it) => self.use_element(it, scope, selection, ticket),
            Order::Open(name) => self.open(name, scope, ticket),
            Order::Tab(name) => self.tab(name, scope, ticket),
            Order::Cancel { any } => self.cancel(*any, scope, ticket),
            Order::Copy(png) => self.copy(png, scope.mode),
        };
        if matches!(order, Order::Act(Action::Type(text)) if text.contains(char::is_control)) {
            // It went there itself, and a tab in it can take the caret on.
            self.field = None;
        }
        let stepped_aside = std::mem::take(&mut self.stepped_aside);
        if done.is_err() {
            self.let_go();
        }
        if done.is_ok() && matches!(order, Order::Act(Action::Scroll { .. })) {
            self.scrolled = Some(Instant::now());
        }
        let done = Done { stepped_aside, ..done? };
        match (menu, closing, moving) {
            (Some(menu), ..) if self.has_closed(&menu, ticket) => Ok(Done {
                at: Instant::now(),
                ..done
            }),
            (_, Some(closing), _) => self.sees_it_close(&closing, done, ticket),
            (_, _, Some(moving)) => self.sees_it_move(&moving, done, ticket),
            _ => Ok(done),
        }
    }

    pub fn held(&self) -> Vec<String> {
        self.held.names()
    }

    /// Where the next keys go when nothing comes to the front.
    pub fn app(&self) -> Option<Process> {
        self.app
    }

    pub fn sent(&self) -> Option<Sent> {
        self.sent.clone()
    }

    /// What comes now does not go on from the lines until now.
    pub fn forget(&mut self) {
        self.app = None;
        self.field = None;
    }

    /// Everything goes up where it went down. The names of what did.
    pub fn let_go(&mut self) -> Vec<String> {
        self.selection = None;
        let held = std::mem::take(&mut self.held);
        for event in held.let_go() {
            // The others go up also when one does not.
            let _ = self
                .poster
                .post(&event, held.way(&event.input, Route::all(To::Nowhere)));
        }
        held.names()
    }

    fn copy(&self, png: &[u8], mode: Mode) -> Result<Done, Refusal> {
        if !png.starts_with(PNG) || png.len() > LARGEST_PICTURE {
            return Err(Refusal::saying(NotDone::BadCommand, NO_PICTURE));
        }
        let at = Instant::now();
        let is_copied = mode == Mode::DryRun || self.workspace.copy(png);
        is_copied
            .then(|| Done::since(at))
            .ok_or_else(|| Refusal::new(NotDone::CopyFailed))
    }
}

fn no_app() -> Refusal {
    Refusal::new(NotDone::NoTargetApp)
}

/// Whether the caret is surely where it was, or a text is on its way there.
fn leaves_the_caret(order: &Order) -> bool {
    match order {
        Order::Act(action) => matches!(action, Action::Type(_) | Action::Move(_) | Action::Scroll { .. }),
        Order::Copy(_) => true,
        Order::Use(_) | Order::Open(_) | Order::Tab(_) | Order::Cancel { .. } => false,
    }
}
