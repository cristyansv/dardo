//! A line about one element of an app.

use std::time::Instant;

use dardo_lines::{Button, Deed};
use dardo_protocol::{Mode, NotDone};
use dardo_system::{Facts, Process};

use super::send::only_keys;
use super::{Runner, no_app};
use crate::brake::Ticket;
use crate::field::{self, Selection};
use crate::order::{Action, Done, Refusal, Scope, Use};
use crate::plan::{Route, To};
use crate::{chords, find};

impl Runner {
    pub(super) fn use_element(
        &mut self,
        it: &Use,
        scope: &Scope,
        selection: Option<Selection>,
        ticket: &Ticket,
    ) -> Result<Done, Refusal> {
        let app = scope.app.as_ref();
        let process = app.and_then(|app| self.process_of(app)).ok_or_else(no_app)?;
        if it.element.pid() != process.pid {
            return Err(Refusal::new(NotDone::OffTargetElement));
        }
        let now = find::unchanged(&it.element, &it.as_it_was)?;
        if !now.enabled && it.deed != Deed::Focus {
            return Err(Refusal::new(NotDone::ElementDisabled));
        }
        let at = Instant::now();
        if scope.mode != Mode::DryRun {
            let used = self.use_in(process, it, &now, scope, selection, ticket);
            used.map_err(|refused| refused.since(at))?;
        }
        Ok(Done {
            secret: matches!(it.deed, Deed::Type(_)) && self.is_secret(Some(&now), process),
            ..Done::since(at)
        })
    }

    fn use_in(
        &mut self,
        process: Process,
        it: &Use,
        now: &Facts,
        scope: &Scope,
        selection: Option<Selection>,
        ticket: &Ticket,
    ) -> Result<(), Refusal> {
        let root = self.desk.elements(process.pid);
        let mut is_selected = false;
        if let (Some(selection), Deed::Type(text)) = (selection, &it.deed) {
            if selection.replace(&root, Some(&it.element), text, ticket)? {
                return Ok(());
            }
            // The keys go over it. A click would take that away.
            is_selected = true;
        }
        // With a key held, it is a click of another kind.
        let may_ask = self.held.is_empty();
        let is_done = is_selected
            || may_ask
                && match it.deed {
                    Deed::Press if !now.takes_text() => {
                        it.element.can("AXPress") && ticket.holds() && it.element.perform("AXPress")
                    }
                    _ => self.focus(&it.element, ticket),
                };
        if !is_done {
            self.click_on(it, now, scope, ticket)?;
        }
        let Deed::Type(text) = &it.deed else { return Ok(()) };
        // After a click the caret can still be in another field. The keys come
        // after the click.
        let has_caret = || is_done || root.focused().is_some_and(|field| field.is(&*it.element));
        if may_ask && !is_selected && has_caret() && field::insert(&it.element, now, text, ticket) {
            return Ok(());
        }
        if scope.mode == Mode::Drive && !self.is_front(process) {
            if is_done && !is_selected {
                self.click_on(it, now, scope, ticket)?;
            }
            if !self.comes_forward(process, ticket) {
                return Err(Refusal::new(NotDone::OffTargetElement));
            }
        }
        if scope.mode == Mode::Background {
            self.is_in_reach(&it.element, &root, ticket)?;
        }
        let events = self.plan(&Action::Type(text.clone()));
        let (route, front) = match scope.mode {
            Mode::Drive => (only_keys(process), Some(process)),
            _ => (Route::all(To::Process(process.pid)), None),
        };
        chords::check(&events, &self.held, true)?;
        self.send(&events, route, front, ticket).map(drop)
    }

    /// For an element that does not do it when it is asked to.
    fn click_on(&mut self, it: &Use, now: &Facts, scope: &Scope, ticket: &Ticket) -> Result<(), Refusal> {
        if it.only_ax {
            return Err(Refusal::new(NotDone::AxFocusFailed));
        }
        let center = now.area.map(|area| area.center());
        let at = center
            .filter(|at| it.seen.contains(*at))
            .ok_or_else(|| Refusal::new(NotDone::NoFrameMapping))?;
        let (button, count) = (Button::Left, 1);
        self.act(&Action::Click { at, button, count }, scope, None, ticket)
            .map(drop)
    }
}
