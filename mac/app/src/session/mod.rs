//! A session with the brain: it sees the screen, and what it wants done is
//! done here.

mod frames;
mod plan;
mod report;
mod screen;
mod tables;
#[cfg(test)]
mod tests;
mod told;
mod user;
mod wanted;
mod worker;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::convert::Infallible;
use std::future::{pending, poll_fn};
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_eyes::Seen;
use freefall_hands::Hands;
use freefall_kernel::connection::Message;
use freefall_kernel::job::{off_thread, unless};
use freefall_kernel::wire::Wire;
use freefall_protocol::brain::{
    AxElement, AxFocus, AxResult, InkDraw, LiveActivity, SafetyEvent, SafetyOutcome, Speaker, Unread,
};
use freefall_protocol::media::{self, MediaKind};
use freefall_protocol::{AxPlace, AxQuery, BrainEvent, Label, Mode, TaskUpdated, ev};
use freefall_system::{Desk, Mapping, Rect};
use futures_util::future::join5;
use serde_json::Value;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::sleep;

pub use self::plan::Plan;
use self::report::{Known, Typing, Work};
use self::screen::Screen;
#[cfg(test)]
pub use self::told::On;
pub use self::told::{Sees, Showing, Told};
use self::worker::Worker;

/// How often the brain hears about the Mac.
const REPORTS: Duration = Duration::from_millis(500);

/// What a session works with.
pub struct Devices {
    pub desk: Arc<dyn Desk>,
    pub hands: Rc<Hands>,
    /// Told whether the user has something to interrupt now.
    pub heed: Box<dyn Fn(bool)>,
}

pub struct Session {
    devices: Devices,
    wire: Rc<Wire>,
    told: UnboundedSender<Told>,
    screen: Rc<Screen>,
    worker: Worker,
    /// What the brain says it is doing.
    label: Cell<Label>,
    /// It was told to stop, and has not said yet that it did.
    stopping: Cell<bool>,
    /// The task at work.
    task: RefCell<Option<Value>>,
    question: RefCell<Option<Question>>,
    typing: RefCell<Option<Typing>>,
    sees: Cell<bool>,
    /// What it asks of accessibility, the first question first.
    queries: RefCell<VecDeque<AxQuery>>,
    asks: Notify,
}

/// Something the user has to say yes or no to.
struct Question {
    id: String,
    line: Option<String>,
    since: Instant,
}

impl Session {
    /// `brain`: where it hears the app. It hears of the session first.
    pub fn open(plan: Plan, brain: UnboundedSender<Message>, devices: Devices) -> (Session, UnboundedReceiver<Told>) {
        let (told, news) = unbounded_channel();
        let wire = Rc::new(Wire::new(brain));
        wire.tell(ev::SESSION_CREATE, &plan.greeting());
        let screen = Rc::new(Screen::new(wire.clone(), devices.desk.clone()));
        let hands = devices.hands.clone();
        let session = Session {
            worker: Worker::new(plan, hands, screen.clone(), wire.clone(), told.clone()),
            devices,
            wire,
            told,
            screen,
            label: Cell::new(Label::Listening),
            stopping: Cell::default(),
            task: RefCell::default(),
            question: RefCell::default(),
            typing: RefCell::default(),
            sees: Cell::default(),
            queries: RefCell::default(),
            asks: Notify::new(),
        };
        (session, news)
    }

    /// Goes on until the brain is gone. `seen`: what the eyes see.
    pub async fn work(&self, heard: UnboundedReceiver<Message>, seen: UnboundedReceiver<Seen>) {
        let beside = join5(
            self.follow_eyes(seen),
            self.screen.list(),
            self.follow_queries(),
            self.report(),
            self.worker.work(),
        );
        let mut all = pin!(unless(self.follow_brain(heard), beside));
        // Whatever happened, the user can interrupt it from now on.
        poll_fn(|cx| {
            let done = all.as_mut().poll(cx);
            (self.devices.heed)(self.is_busy());
            done.map(drop)
        })
        .await;
        self.tell(Told::Ended);
    }

    fn rest(&self) {
        self.worker.stop();
        self.void_question();
    }

    fn void_question(&self) {
        if self.question.take().is_some() {
            self.tell(Told::NeverMind);
        }
    }

    fn held(&self) -> Vec<String> {
        self.devices.hands.work().held()
    }

    fn is_busy(&self) -> bool {
        // The agent has its own pointer there, so the user goes on with
        // theirs.
        let beside_user = matches!(self.worker.plan.mode, Mode::Background | Mode::Guide);
        let acts = matches!(self.label.get(), Label::Thinking | Label::Working) || !self.worker.is_idle();
        !beside_user && !self.stopping.get() && (acts || !self.held().is_empty())
    }

    async fn follow_eyes(&self, mut seen: UnboundedReceiver<Seen>) -> Infallible {
        while let Some(seen) = seen.recv().await {
            let sees = match seen {
                Seen::Bound(_, process) => {
                    self.screen.shared.set(Some(process));
                    continue;
                }
                Seen::Shot(shot) => {
                    if self.screen.hides.take().is_some() {
                        // The brain believes no picture that comes before.
                        self.tell_state();
                    }
                    self.screen.show(&shot);
                    if self.sees.replace(true) {
                        continue;
                    }
                    Sees::Screen
                }
                Seen::Held(why) => {
                    self.screen.hides.set(Some(why));
                    self.tell_state();
                    Sees::Hidden(why)
                }
                Seen::Lost { why, again } => Sees::Lost { why, again },
            };
            self.sees.set(sees == Sees::Screen);
            self.tell(Told::Sees(sees));
        }
        pending().await
    }

    async fn follow_queries(&self) -> Infallible {
        loop {
            let query = self.queries.borrow_mut().pop_front();
            let Some(query) = query else {
                self.asks.notified().await;
                continue;
            };
            let mut found = AxResult {
                query_id: query.query_id,
                ..AxResult::default()
            };
            match (query.unread, query.focus, query.at, query.opens) {
                (Some(true), ..) => found.unread = self.unread().await,
                (_, Some(true), ..) => found.elements.extend(self.focused().await.map(Typing::element)),
                (_, _, Some(at), _) => found.elements.extend(self.under(at).await),
                (.., Some(name)) => found.elements.extend(self.worker.finds(name).await.map(app)),
                _ => {
                    if let Some(scope) = self.place().sees(&*self.devices.desk) {
                        found.elements = self.screen.search(scope).await;
                    }
                }
            }
            self.wire.tell(ev::AX_RESULT, &found);
        }
    }

    async fn under(&self, at: AxPlace) -> Option<AxElement> {
        let picture = self.screen.frames.borrow().mapping(Some(at.frame_seq))?;
        let place = picture.on_screen(at.x as f64, at.y as f64);
        let scope = self.place().sees(&*self.devices.desk)?;
        self.screen.under(scope, place, picture).await
    }

    /// What has the keys now. Of a password field, too, while it keeps back the
    /// pictures.
    async fn focused(&self) -> Option<Typing> {
        let desk = self.devices.desk.clone();
        let scope = self.place().scope(&*desk)?;
        off_thread(move || Typing::find(&desk, scope)).await
    }

    /// What became of the text that a line sent last to a program in a terminal.
    async fn unread(&self) -> Option<Unread> {
        let sent = self.devices.hands.work().sent()?;
        off_thread(move || sent.now()).await
    }

    async fn report(&self) -> Infallible {
        loop {
            // What a line that runs meanwhile does to it, the next one tells.
            let after_cmd = self.worker.last();
            let found = self.focused().await;
            self.typing.replace(found.map(|found| Typing {
                focus: AxFocus {
                    after_cmd,
                    ..found.focus
                },
                ..found
            }));
            self.tell_state();
            sleep(REPORTS).await;
        }
    }

    fn tell_state(&self) {
        let known = Known {
            down: self.held(),
            hides: self.screen.hides.get().map(|why| why.reason().into()),
            drive: self.worker.plan.drive,
        };
        let typing = self.typing.borrow().clone();
        let state = self.place().report(&*self.devices.desk, typing, known);
        self.wire.tell(ev::CLIENT_STATE, &state);
    }

    fn place(&self) -> Work<'_> {
        Work {
            mode: self.worker.plan.mode,
            only_app: self.worker.plan.only_app.as_deref(),
            shared: self.screen.shared.get(),
            behind: self.devices.hands.work().app(),
            sees_itself: self.worker.plan.sees_itself,
        }
    }

    async fn follow_brain(&self, mut heard: UnboundedReceiver<Message>) {
        while let Some(message) = heard.recv().await {
            let done = match message {
                Message::Text(text) => BrainEvent::parse(&text).map(|event| self.receive(event)),
                Message::Media(media) => media::decode(&media).map(|(kind, _, _, sound)| {
                    if kind == MediaKind::VoiceOut {
                        let samples = sound.as_chunks::<2>().0.iter();
                        self.tell(Told::Voice(samples.map(|sample| i16::from_le_bytes(*sample)).collect()));
                    }
                }),
            };
            if let Err(why) = done {
                eprintln!("the brain said something else: {why}");
            }
        }
    }

    fn receive(&self, event: BrainEvent) {
        self.tell(match event {
            BrainEvent::SessionCreated(_) => return,
            BrainEvent::Label(news) => {
                let Some(label) = Label::parse(&news.label) else { return };
                self.label.set(label);
                if label.is_rest() {
                    self.stopping.set(false);
                    self.rest();
                } else if label != Label::Asking {
                    self.void_question();
                }
                Told::Label(label)
            }
            BrainEvent::Commands(batch) => {
                for line in batch.cmds {
                    match self.stopping.get() {
                        true => self.worker.refuse(&line),
                        false => self.worker.add(line),
                    }
                }
                return;
            }
            BrainEvent::ConfirmRequest(request) => {
                if self.stopping.get() {
                    return;
                }
                self.question.replace(Some(Question {
                    id: request.confirm_id,
                    line: request.cmd_id,
                    since: Instant::now(),
                }));
                Told::Asks {
                    about: request.summary,
                    by_itself: request.by_itself == Some(true),
                    within: Duration::try_from_secs_f64(request.countdown_s).unwrap_or_default(),
                }
            }
            BrainEvent::SafetyStarted(check) => {
                let Some(place) = check.target.zip(self.picture(&check)) else {
                    return;
                };
                let (at, picture) = place;
                Told::Plans(picture.on_screen(at.x, at.y))
            }
            BrainEvent::SafetyFinished(check) => match check.outcome {
                Some(SafetyOutcome::Block) => Told::GivesUp(check.reason),
                _ if check.withdrawn == Some(true) => Told::GivesUp(None),
                _ => return,
            },
            BrainEvent::InkDraw(ink) => {
                let Some(picture) = self.screen.frames.borrow().mapping(None) else {
                    return;
                };
                Told::Looked(ink.shape, area(&ink, picture), Duration::from_millis(ink.ttl_ms))
            }
            BrainEvent::AxQuery(query) => {
                self.queries.borrow_mut().push_back(query);
                self.asks.notify_one();
                return;
            }
            BrainEvent::Say(said) => Told::Says(said.text),
            BrainEvent::Error(error) => Told::Error(error),
            BrainEvent::PlanUpdated(plan) => Told::ToDo(plan),
            BrainEvent::TaskUpdated(task) => {
                self.follow_task(&task);
                Told::Task(task)
            }
            BrainEvent::ClockReport(report) => Told::Clock(report),
            BrainEvent::OrderEnded(order) => Told::Order(order),
            BrainEvent::LiveState(state) => Told::Live(state),
            BrainEvent::LiveTranscript(words) => Told::Heard(words),
            BrainEvent::LiveActivity(activity) => {
                self.follow_talk(&activity);
                Told::Talks(activity)
            }
            BrainEvent::TokensToday(tokens) => Told::Tokens(tokens),
        });
    }

    /// The lines of a task go on from each other, and from no others.
    fn follow_task(&self, task: &TaskUpdated) {
        let mut at_work = self.task.borrow_mut();
        let is_active = task.state == "active";
        if is_active != (at_work.as_ref() == Some(&task.task_id)) {
            *at_work = is_active.then(|| task.task_id.clone());
            self.devices.hands.forget();
        }
    }

    /// Live has nothing left to do and nobody cut it off: what comes next is
    /// new. A task goes on beside that.
    fn follow_talk(&self, activity: &LiveActivity) {
        let cut_off = activity.interrupted == Some(true);
        let is_done = activity.who == Speaker::Agent && !activity.active && !cut_off;
        if is_done && self.task.borrow().is_none() {
            self.devices.hands.forget();
        }
    }

    fn picture(&self, check: &SafetyEvent) -> Option<Mapping> {
        self.screen.frames.borrow().mapping(check.frame_seq)
    }

    fn tell(&self, news: Told) {
        // The app that let go of its session wants to hear nothing more.
        let _ = self.told.send(news);
    }
}

/// As accessibility would list it.
fn app(name: String) -> AxElement {
    AxElement {
        role: "AXApplication".into(),
        title: Some(name),
        ..AxElement::default()
    }
}

/// Where on the screens.
fn area(ink: &InkDraw, picture: Mapping) -> Rect {
    let place = |x, y| picture.on_screen(x as f64, y as f64);
    let (from, to) = (place(ink.x, ink.y), place(ink.x + ink.w, ink.y + ink.h));
    Rect::new(from.x, from.y, to.x - from.x, to.y - from.y)
}
