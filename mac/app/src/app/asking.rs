//! What the user asks for in writing.

use super::{App, Request};
use crate::notice::Notice;
use crate::view::Rehearsal;

impl App {
    pub(super) fn ask(&mut self, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            // Whatever is only shown has to make room.
            self.view.rehearsal = None;
            self.show.stage.user_begins();
            self.tongue.hears(text);
            self.want(Request::Ask(text.into()));
        }
    }

    pub(super) fn rehearse(&mut self, text: String) {
        self.view.rehearsal = Some(Rehearsal::Runs);
        self.want(Request::Rehearse(text));
    }

    fn want(&mut self, request: Request) {
        self.try_again();
        self.wants.request = Some(request);
        if self.asks(false) {
            self.notify(&Notice::line("First see what is sent"));
        }
    }

    /// Hands what the user asked for to the session, if there is one.
    pub(super) fn deliver(&mut self) {
        let Some(open) = &mut self.open else { return };
        let Some(request) = self.wants.request.take() else {
            return;
        };
        if self.tasks.active().is_none() {
            open.look();
        }
        match request {
            Request::Ask(text) => open.session.ask(text, false),
            Request::Rehearse(text) => open.session.ask(text, true),
        }
    }

    pub(super) fn agree(&mut self, yes: bool) {
        let Some(sharing) = self.sharing(self.view.settings.live) else {
            return;
        };
        if yes {
            self.change(move |settings| {
                let agreed = settings.agreed.get_or_insert_default();
                agreed.extend(sharing.to().iter().cloned());
            });
        } else {
            self.wants.request = None;
            self.view.rehearsal = None;
            if self.agreed(false) {
                // It was about somebody who is there for Live only.
                self.change(|settings| settings.live = false);
            }
        }
    }
}
