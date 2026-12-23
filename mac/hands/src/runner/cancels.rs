//! What the app in front asks goes away, as if the user had said no to it. An
//! Escape is only for a question that is surely there: it stops what runs in a
//! terminal.

use std::time::{Duration, Instant};

use freefall_protocol::{Mode, NotDone};
use freefall_system::{Process, Unanswered};

use super::Runner;
use super::menu::Menu;
use super::send::LOOK;
use crate::brake::Ticket;
use crate::order::{Action, Done, Refusal, Scope, Target};
use crate::plan::{Route, To};
use crate::question::{Question, asked_by};

/// For the app to take it away.
const GOES_WITHIN: Duration = Duration::from_millis(1500);

const SILENT: &str = "the app in front does not say what it shows";
const WRITTEN: &str = "there is something to write in what it asks";

struct Asked {
    app: Process,
    question: Question,
    /// It is a menu.
    menu: Option<Menu>,
}

impl Runner {
    /// `any`: also when there is something to write in it, which is lost then.
    pub(super) fn cancel(&mut self, any: bool, scope: &Scope, ticket: &Ticket) -> Result<Done, Refusal> {
        let asked = self.asked(scope)?;
        if !any && asked.menu.is_none() && asked.question.may_hold_a_text() {
            return Err(Refusal::saying(NotDone::NothingToCancel, WRITTEN));
        }
        let at = Instant::now();
        if scope.mode == Mode::DryRun {
            return Ok(Done::since(at));
        }
        self.say_no(&asked, ticket)?;
        let (until, mut not_yet) = (Instant::now() + GOES_WITHIN, at);
        loop {
            let now = Instant::now();
            if self.has_gone(&asked) {
                return Ok(Done::since(not_yet));
            }
            if !ticket.rest(LOOK) {
                return Err(Refusal::new(NotDone::Interrupted).since(at));
            }
            if now >= until {
                return Err(Refusal::new(NotDone::NotClosed).since(at));
            }
            not_yet = now;
        }
    }

    fn asked(&self, scope: &Scope) -> Result<Asked, Refusal> {
        let nothing = || Refusal::new(NotDone::NothingToCancel);
        let app = self.app_in_front(scope).ok_or_else(nothing)?;
        // It lies over all else, and takes every key.
        if let Some((menu, element)) = self.open_menu(app) {
            let question = Question { element, button: None };
            return Ok(Asked {
                app,
                question,
                menu: Some(menu),
            });
        }
        match asked_by(&self.desk.elements(app.pid)) {
            Ok(Some(question)) => Ok(Asked {
                app,
                question,
                menu: None,
            }),
            Ok(None) => Err(nothing()),
            Err(_) => Err(Refusal::saying(NotDone::NothingToCancel, SILENT)),
        }
    }

    /// `None`: it is another than the only one to act in, or Freefall itself.
    fn app_in_front(&self, scope: &Scope) -> Option<Process> {
        let front = self.desk.front()?.pid;
        let app = self
            .desk
            .process(front)
            .filter(|_| front != std::process::id() as i32)?;
        let is_it = |only: &Target| self.process_of(only) == Some(app);
        scope.app.as_ref().is_none_or(is_it).then_some(app)
    }

    fn say_no(&mut self, asked: &Asked, ticket: &Ticket) -> Result<(), Refusal> {
        if !ticket.holds() {
            return Err(Refusal::new(NotDone::Interrupted));
        }
        let Question { element, button } = &asked.question;
        if let Some(button) = button {
            button.perform("AXPress");
            return Ok(());
        }
        // It may have gone by itself, and what is under it would get the key.
        if element.can("AXCancel") && element.perform("AXCancel") || self.has_gone(asked) {
            return Ok(());
        }
        let escape = self.plan(&Action::Press(vec!["escape"]));
        self.send(&escape, Route::all(To::Process(asked.app.pid)), None, ticket)?;
        Ok(())
    }

    fn has_gone(&self, asked: &Asked) -> bool {
        if let Some(menu) = &asked.menu {
            return self.is_away(menu);
        }
        match asked.question.element.ask(&["AXRole"]).pop() {
            // Its app can keep it for the next time.
            Some(Ok(Some(_))) => matches!(asked_by(&self.desk.glance(asked.app.pid)), Ok(None)),
            Some(Err(Unanswered::NoReply | Unanswered::NotAllowed)) => false,
            _ => true,
        }
    }
}
