//! A line that acts at a place, or where the caret is.

use std::time::Instant;

use freefall_lines::Button;
use freefall_lines::keys::{is_media, is_screenshot};
use freefall_protocol::Mode;
use freefall_system::Handle;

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
        Action::Press(keys) => keys.iter().any(|key| is_media(key)) || is_screenshot(keys),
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
        let only = app.filter(|app| app.alone);
        let there = only.and_then(|app| self.process_of(app)).map(|app| app.pid);
        let measured = match scope.mode {
            Mode::DryRun => None,
            _ => self.measured(action, there, ticket)?,
        };
        let events = self.plan(measured.as_ref().unwrap_or(action));
        chords::check(&events, &self.held, only.is_some())?;
        match only {
            _ if scope.mode == Mode::DryRun => self.send(&events, Route::all(To::Nowhere), None, ticket),
            None => self.send(&events, Route::all(To::System), None, ticket),
            Some(app) => {
                let process = self.process_of(app).ok_or_else(no_app)?;
                aim::check(&*self.desk, &app.name, process.pid, &aim::presses(&events))?;
                self.send(&events, only_keys(process), Some(process), ticket)
            }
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
        let process = self.app_behind(app, action.place()).ok_or_else(no_app)?;
        self.app = Some(process);
        let root = self.desk.elements(process.pid);
        let at = Instant::now();
        if let (Some(selection), Action::Type(text)) = (selection, action) {
            let replaced = selection.replace(&root, None, text, ticket);
            return replaced.map(|()| Done::since(at)).map_err(|refused| refused.since(at));
        }
        if self.held.is_empty() && self.ask(&root, action, ticket)? {
            return Ok(Done::since(at));
        }
        let measured = self.measured(action, Some(process.pid), ticket)?;
        let events = self.plan(measured.as_ref().unwrap_or(action));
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
            Action::Type(text) => {
                let field = self.field_of(app);
                field.is_some_and(|field| field::insert(&field, text, ticket))
            }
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
    fn field_of(&self, app: &Handle) -> Option<Handle> {
        let fields = [app.focused(), self.field.clone()].into_iter().flatten();
        let takes_text = |field: &Handle| field.facts().is_some_and(|facts| facts.takes_text());
        fields.filter(|field| field.pid() == app.pid()).find(takes_text)
    }
}
