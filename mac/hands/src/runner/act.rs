//! A line that acts at a place, or where the caret is.

use std::time::Instant;

use dardo_lines::Button;
use dardo_lines::keys::{is_media, is_modifier, is_screenshot};
use dardo_protocol::Mode;
use dardo_system::{Facts, Handle, Process};

use super::send::only_keys;
use super::{Runner, no_app};
use crate::brake::Ticket;
use crate::field::{self, Selection};
use crate::order::{Action, Done, Refusal, Scope, Target};
use crate::plan::{Route, To};
use crate::{aim, chords, find};

/// No app would do anything with those keys: they are for the sound, the brightness or the music, or take a picture of
/// the screen.
fn is_for_the_mac(action: &Action) -> bool {
    match action {
        Action::Press(keys) => {
            let is_media =
                keys.iter().any(|key| is_media(key)) && keys.iter().all(|key| is_media(key) || is_modifier(key));
            is_media || is_screenshot(keys)
        }
        Action::Hold(key) | Action::Release(key) => is_media(key),
        _ => false,
    }
}

impl Runner {
    pub(super) fn act(
        &mut self,
        action: &Action,
        scope: &Scope,
        selection: Option<Selection>,
        ticket: &Ticket,
    ) -> Result<Done, Refusal> {
        let app = scope.app.as_ref();
        if scope.mode == Mode::Background && !is_for_the_mac(action) {
            return self.act_behind(action, app, selection, ticket);
        }
        self.make_way(action, scope, ticket)?;
        let there = app.and_then(|app| self.process_of(app)).map(|app| app.pid);
        let fitted = match scope.mode {
            Mode::DryRun => None,
            _ => self.fitted(action, there, ticket)?,
        };
        if let Some(fitted) = &fitted {
            // A scroll can turn elsewhere than the line said.
            self.make_way(fitted, scope, ticket)?;
        }
        let events = self.plan(fitted.as_ref().unwrap_or(action));
        chords::check(&events, &self.held, app.is_some())?;
        match app {
            _ if scope.mode == Mode::DryRun => self.send(&events, Route::all(To::Nowhere), None, ticket),
            None => self.send(&events, Route::all(To::System), None, ticket),
            Some(app) => {
                let process = self.process_of(app).ok_or_else(no_app)?;
                aim::check(&*self.desk, &app.name, process.pid, &aim::presses(&events))?;
                self.send(&events, only_keys(process), Some(process), ticket)
            }
        }
    }

    /// The same for the app that is there: a scroll by its distance, and a
    /// shortcut by the keys that the user's keyboard has for it. `None`: as it
    /// is.
    fn fitted(&self, action: &Action, app: Option<i32>, ticket: &Ticket) -> Result<Option<Action>, Refusal> {
        match action {
            Action::Press(keys) => Ok(self.shortcut(keys, app).map(Action::Press)),
            _ => self.measured(action, app, ticket),
        }
    }

    /// In an app that stays where it is: the app does it when it is asked to,
    /// else it gets events that only it sees.
    fn act_behind(
        &mut self,
        action: &Action,
        app: Option<&Target>,
        selection: Option<Selection>,
        ticket: &Ticket,
    ) -> Result<Done, Refusal> {
        // With one app only, the picture shows nothing else.
        if app.is_none()
            && let Some(answer) = self.answer_for(action)
        {
            return self.act_on(answer, action, ticket);
        }
        let process = self.app_behind(app, action.place()).ok_or_else(no_app)?;
        self.app = Some(process);
        if let Action::Type(text) = action {
            return self.type_behind(text, process, selection, ticket);
        }
        let root = self.desk.elements(process.pid);
        let at = Instant::now();
        if self.held.is_empty() && self.ask(&root, action, ticket)? {
            return Ok(Done::since(at));
        }
        self.send_behind(action, process, ticket)
    }

    fn type_behind(
        &mut self,
        text: &str,
        process: Process,
        selection: Option<Selection>,
        ticket: &Ticket,
    ) -> Result<Done, Refusal> {
        let root = self.desk.elements(process.pid);
        let at = Instant::now();
        if let Some(selection) = selection {
            return match selection.replace(&root, None, text, ticket) {
                Ok(true) => Ok(Done::since(at)),
                // Over what is selected.
                Ok(false) => self.send_behind(&Action::Type(text.into()), process, ticket),
                Err(refused) => Err(refused.since(at)),
            };
        }
        // With a key held, it is no text for a field.
        let field = self.held.is_empty().then(|| self.field_of(&root)).flatten();
        let secret = self.is_secret(field.as_ref().map(|(_, facts)| facts), process);
        let done = match field {
            Some((field, facts)) if field::insert(&field, &facts, text, ticket) => Done::since(at),
            field => {
                if let Some((field, _)) = field {
                    self.is_in_reach(&field, &root, ticket)?;
                }
                self.send_behind(&Action::Type(text.into()), process, ticket)?
            }
        };
        Ok(Done { secret, ..done })
    }

    /// Whether what is typed there may be a password.
    pub(super) fn is_secret(&self, field: Option<&Facts>, app: Process) -> bool {
        match field {
            Some(facts) if facts.is_secret() => true,
            Some(facts) if facts.takes_text() => false,
            // Nobody knows, unless macOS does.
            _ => !self.is_front(app),
        }
    }

    fn send_behind(&mut self, action: &Action, process: Process, ticket: &Ticket) -> Result<Done, Refusal> {
        let fitted = self.fitted(action, Some(process.pid), ticket)?;
        let events = self.plan(fitted.as_ref().unwrap_or(action));
        chords::check(&events, &self.held, true)?;
        self.send(&events, Route::all(To::Process(process.pid)), None, ticket)
    }

    /// Through accessibility. Whether the app did it: when not, nothing
    /// happened yet. It can take a while to say what is there, so nothing is
    /// done before the ticket is looked at once more.
    fn ask(&mut self, app: &Handle, action: &Action, ticket: &Ticket) -> Result<bool, Refusal> {
        Ok(match action {
            Action::Click {
                at,
                button: Button::Left,
                count: 1,
            } => match app.under(*at).and_then(find::target_of) {
                Some(find::Target::Field(field)) => self.focus(&field, ticket),
                Some(find::Target::Control(control)) => ticket.holds() && control.perform("AXPress"),
                None => false,
            },
            Action::Press(keys) if field::is_select_all(keys) => match field::open_field(app) {
                Some(field) => {
                    self.selection = Some(Selection::all(field, ticket)?);
                    true
                }
                None => false,
            },
            Action::Press(keys) => {
                let means = match keys[..] {
                    ["return"] => "AXConfirm",
                    ["escape"] => "AXCancel",
                    _ => return Ok(false),
                };
                app.focused()
                    .is_some_and(|element| element.can(means) && ticket.holds() && element.perform(means))
            }
            _ => false,
        })
    }

    pub(super) fn focus(&mut self, field: &Handle, ticket: &Ticket) -> bool {
        let is_set = ticket.holds() && field.focus();
        if is_set {
            self.field = Some(field.clone());
        }
        is_set
    }

    /// The one with the caret, else the one that the last click was on.
    pub(super) fn field_of(&self, app: &Handle) -> Option<(Handle, Facts)> {
        let fields = [app.focused(), self.field.clone()].into_iter().flatten();
        let its_own = fields.filter(|field| field.pid() == app.pid());
        let mut known = its_own.filter_map(|field| field.facts().map(|facts| (field, facts)));
        known.find(|(_, facts)| facts.takes_text())
    }
}
