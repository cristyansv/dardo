//! Does what the lines of the brain say, one after another.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::convert::Infallible;
use std::rc::Rc;
use std::time::Instant;

use freefall_hands::{Action, Done, Hands, Order, Refusal, Scope, Target, unchanged};
use freefall_kernel::job::{off_thread, unless};
use freefall_kernel::wire::Wire;
use freefall_lines::verb_of;
use freefall_protocol::brain::{CommandResult, CommandResults};
use freefall_protocol::{Mode, NotDone, WireCommand, ev};
use serde_json::{Map, json};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{Notify, oneshot};
use tokio::time::sleep;

use super::plan::Plan;
use super::screen::Screen;
use super::told::{Showing, Told};
use super::wanted::{Wanted, What};
use crate::tasks::Step;
use crate::words;

/// A line whose text nobody is shown.
const HIDDEN: &str = "type [redacted]";

pub struct Worker {
    pub plan: Plan,
    hands: Rc<Hands>,
    screen: Rc<Screen>,
    wire: Rc<Wire>,
    told: UnboundedSender<Told>,
    /// The first one runs.
    lines: RefCell<VecDeque<WireCommand>>,
    /// Before the next one runs, nothing stays held.
    lets_go: Cell<bool>,
    news: Notify,
    stopped: Notify,
    /// The last line that has run.
    last: RefCell<Option<String>>,
    /// The last line the user was asked about, and for how long, in
    /// milliseconds.
    asked: RefCell<Option<(String, f64)>>,
}

impl Worker {
    pub fn new(
        plan: Plan,
        hands: Rc<Hands>,
        screen: Rc<Screen>,
        wire: Rc<Wire>,
        told: UnboundedSender<Told>,
    ) -> Worker {
        Worker {
            plan,
            hands,
            screen,
            wire,
            told,
            lines: RefCell::default(),
            lets_go: Cell::default(),
            news: Notify::new(),
            stopped: Notify::new(),
            last: RefCell::default(),
            asked: RefCell::default(),
        }
    }

    pub fn add(&self, line: WireCommand) {
        self.lines.borrow_mut().push_back(line);
        self.news.notify_one();
    }

    /// It comes from a plan that was stopped.
    pub fn refuse(&self, line: &WireCommand) {
        self.answer(line, &Err(Refusal::new(NotDone::Interrupted)));
    }

    /// No line is wanted any more, and nothing stays held. The brain waits
    /// for none of the answers.
    pub fn stop(&self) {
        self.lines.borrow_mut().clear();
        self.lets_go.set(true);
        self.stopped.notify_waiters();
        self.news.notify_one();
    }

    pub fn is_idle(&self) -> bool {
        self.lines.borrow().is_empty()
    }

    pub fn last(&self) -> Option<String> {
        self.last.borrow().clone()
    }

    pub fn was_asked(&self, line: String, since: Instant) {
        let took = since.elapsed().as_secs_f64() * 1000.0;
        self.asked.replace(Some((line, took)));
    }

    pub async fn work(&self) -> Infallible {
        loop {
            let stopped = self.stopped.notified();
            if self.lets_go.take() {
                self.hands.let_go().await;
                continue;
            }
            let line = self.lines.borrow().front().cloned();
            let Some(line) = line else {
                self.news.notified().await;
                continue;
            };
            if unless(stopped, self.run(&line)).await.is_ok() {
                self.lines.borrow_mut().pop_front();
            }
        }
    }

    async fn run(&self, line: &WireCommand) {
        let wanted = {
            let (frames, tables) = (self.screen.frames.borrow(), self.screen.tables.borrow());
            Wanted::read(line, self.plan.mode, &frames, &tables)
        };
        let (text, done) = match wanted {
            Ok(wanted) => (words::did(&wanted.line), self.carry_out(wanted).await),
            Err(refusal) => (Some(line.line.clone()), Err(refusal)),
        };
        self.answer(line, &done);
        self.last.replace(Some(line.cmd_id.clone()));
        if let Err(Refusal { note: Some(note), .. }) = &done {
            // The model would read the name of another app in the picture.
            let note = match self.plan.sees_itself {
                true => "Blocked by another app",
                false => note,
            };
            self.tell(Told::Blocked(note.into()));
        }
        if let Some(text) = text {
            let asked = self.asked.borrow_mut().take_if(|(asked, _)| *asked == line.cmd_id);
            // The step is listed and kept in a file, so a text that is not known
            // to be in another field than one for a password is not in it.
            let types = verb_of(&line.line).as_deref() == Some("type");
            let is_open = done.as_ref().is_ok_and(|done| !done.secret);
            let (shown, text) = match types && !is_open {
                true => (HIDDEN.into(), "Typed".into()),
                false => (line.line.clone(), text),
            };
            self.tell(Told::Step(Step {
                command: line.cmd_id.clone(),
                line: shown,
                text,
                ok: done.is_ok(),
                asked: asked.map_or(0.0, |(_, took)| took),
                ..Step::default()
            }));
        }
    }

    /// The app of that name, if this session may open it.
    pub async fn finds(&self, name: String) -> Option<String> {
        self.hands.finds(name, self.scope(self.plan.mode)).await
    }

    fn scope(&self, mode: Mode) -> Scope {
        let only = |name: &String| Target {
            name: name.clone(),
            shared: self.screen.shared.get(),
        };
        Scope {
            mode,
            app: self.plan.only_app.as_ref().map(only),
            sees_itself: self.plan.sees_itself,
        }
    }

    async fn carry_out(&self, wanted: Wanted) -> Result<Done, Refusal> {
        let at = Instant::now();
        match wanted.what {
            What::Nothing => {}
            What::Rest(time) => sleep(time).await,
            What::Show(on) => {
                if let Some((element, as_it_was)) = on.element.clone() {
                    off_thread(move || unchanged(&element, &as_it_was)).await?;
                }
                let (done, shown) = oneshot::channel();
                let line = wanted.line;
                self.tell(Told::Shows(Box::new(Showing { line, on: *on, done })));
                shown
                    .await
                    .unwrap_or_else(|_| Err(Refusal::new(NotDone::Interrupted)))?;
            }
            What::Do { order, at } => {
                if let Some(place) = at {
                    self.tell(Told::Acts(place));
                }
                let text = match &order {
                    Order::Act(Action::Type(text)) => Some(text.clone()),
                    _ => None,
                };
                let types = wanted.line.typed().is_some();
                let hides = || types && self.screen.hides_typing();
                let hid = hides();
                let scope = self.scope(wanted.mode);
                let done = match wanted.sends {
                    true => self.hands.run_to_send(order, scope).await?,
                    false => self.hands.run(order, scope).await?,
                };
                // The text can bring its own Return, and a password field.
                let secret = done.secret || hid || hides();
                if let Some(text) = text.filter(|_| !secret) {
                    self.tell(Told::Types(text));
                }
                return Ok(Done { secret, ..done });
            }
        }
        Ok(Done::since(at))
    }

    fn answer(&self, line: &WireCommand, done: &Result<Done, Refusal>) {
        let (began, error) = match done {
            Ok(done) => (Some(done.at), None),
            Err(refusal) => (refusal.at, Some(refusal.error.to_string())),
        };
        let seen = |done: &Done| {
            let opened = done.opened.as_ref().map(|app| ("opened_app".into(), json!(app)));
            let unread = done.unread.then(|| ("unread".into(), json!(true)));
            let aside = done.stepped_aside.then(|| ("stepped_aside".into(), json!(true)));
            opened.into_iter().chain(unread).chain(aside).collect::<Map<_, _>>()
        };
        let observed = done.as_ref().ok().map(seen).filter(|seen| !seen.is_empty());
        let result = CommandResult {
            cmd_id: line.cmd_id.clone(),
            ok: done.is_ok(),
            at: began.map_or(self.wire.clock.now(), |began| self.wire.clock.at(began.into())),
            error,
            observed,
        };
        self.wire
            .tell(ev::COMMAND_RESULTS, &CommandResults { results: vec![result] });
    }

    fn tell(&self, news: Told) {
        // The app that let go of its session wants to hear nothing more.
        let _ = self.told.send(news);
    }
}
