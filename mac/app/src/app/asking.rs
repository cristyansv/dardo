//! What the user asks for in writing, and what they do with the answer.

use freefall_protocol::Mode;

use super::{App, Request};
use crate::notice::Notice;
use crate::tasks::Step;
use crate::view::{Card, Rehearsal};

/// On the card until it is known what came of it.
const INSERTING: &str = "Inserting";

pub(super) fn problem_card(notice: &Notice) -> Card {
    Card {
        text: notice.full.clone(),
        is_problem: true,
        note: None,
    }
}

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
        self.view.card = None;
        self.wants.request = Some(request);
        if self.asks(false) {
            self.mention(&Notice::line("First see what is sent"));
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

    pub(super) fn answer(&mut self, text: String) {
        if !self.rehearses() {
            self.view.card = Some(Card {
                text,
                is_problem: false,
                note: None,
            });
        }
    }

    pub(super) fn insert_card(&mut self) {
        let Some(card) = &mut self.view.card else { return };
        card.note = Some(match &self.open {
            None => "Freefall is not ready",
            Some(_) if card.text.trim().is_empty() => "Nothing to insert",
            Some(open) => {
                open.session.insert(card.text.clone());
                INSERTING
            }
        });
    }

    /// The answer is written with a line of its own.
    pub(super) fn may_have_inserted(&mut self, step: &Step) {
        let is_dry = self.open.as_ref().is_some_and(|open| open.plan.mode == Mode::DryRun);
        if step.line.starts_with("type ") {
            self.inserted(match (step.ok, is_dry) {
                (false, _) => "Insert did not run",
                (true, true) => "Dry run: planned, nothing typed",
                (true, false) => "Inserted",
            });
        }
    }

    pub(super) fn inserted(&mut self, what: &'static str) {
        if let Some(card) = &mut self.view.card
            && card.note == Some(INSERTING)
        {
            card.note = Some(what);
        }
    }
}
