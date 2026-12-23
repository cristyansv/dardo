//! The hands on a thread of their own: they rest between events, and an app
//! can take its time to answer.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use freefall_system::Process;
use objc2::rc::autoreleasepool;
use tokio::sync::oneshot;

use crate::brake::{Brake, Ticket};
use crate::order::{Done, Order, Refusal, Scope};
use crate::runner::Runner;
use crate::unread::Sent;

/// How long an event of the hands may take to come back as input of the Mac.
const GRACE: Duration = Duration::from_millis(300);

/// One order at a time. When this is dropped, whatever is down goes up.
pub struct Hands {
    jobs: Option<Sender<Job>>,
    brake: Brake,
    work: Work,
    thread: Option<JoinHandle<()>>,
}

type Job = Box<dyn FnOnce(&mut Runner) + Send>;

type Run = fn(&mut Runner, &Order, &Scope, &Ticket) -> Result<Done, Refusal>;

impl Hands {
    /// `make`: on the thread where the hands stay.
    pub fn start(make: impl FnOnce() -> Runner + Send + 'static) -> std::io::Result<Hands> {
        let (jobs, todo) = channel::<Job>();
        let thread = thread::Builder::new().name("hands".into()).spawn(move || {
            // SAFETY: it changes this thread only.
            unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0) };
            let mut runner = make();
            for job in todo {
                autoreleasepool(|_| job(&mut runner));
            }
            runner.let_go();
        })?;
        Ok(Hands {
            jobs: Some(jobs),
            brake: Brake::default(),
            work: Work::default(),
            thread: Some(thread),
        })
    }

    /// Whoever stops waiting for it stops it.
    pub async fn run(&self, order: Order, scope: Scope) -> Result<Done, Refusal> {
        self.begin(Runner::run, order, scope).await
    }

    /// The same for an order that is there to send what is written.
    pub async fn run_to_send(&self, order: Order, scope: Scope) -> Result<Done, Refusal> {
        self.begin(Runner::run_to_send, order, scope).await
    }

    async fn begin(&self, run: Run, order: Order, scope: Scope) -> Result<Done, Refusal> {
        let ticket = self.brake.ticket();
        let mut unless_done = PullOnDrop(Some(&self.brake));
        let done = self.act(move |runner| run(runner, &order, &scope, &ticket)).await;
        unless_done.0 = None;
        done.unwrap_or_else(|| Err(Refusal::told("the hands have stopped")))
    }

    /// Stops what goes on. The names of what went up.
    pub async fn let_go(&self) -> Vec<String> {
        self.brake.pull();
        self.act(Runner::let_go).await.unwrap_or_default()
    }

    /// The lines from now on do not go on from the ones until now: they are for
    /// the app in front, unless they say where. It stops nothing.
    pub fn forget(&self) {
        let work = self.work.clone();
        self.give(move |runner| {
            runner.forget();
            work.now(|now| now.app = runner.app());
        });
    }

    /// The app that a line would open by this name, once the hands have time to
    /// say so.
    pub async fn finds(&self, name: String, scope: Scope) -> Option<String> {
        let (told, found) = oneshot::channel();
        self.give(move |runner| {
            let _ = told.send(runner.finds(&name, &scope));
        });
        found.await.ok()?
    }

    pub fn brake(&self) -> Brake {
        self.brake.clone()
    }

    pub fn work(&self) -> Work {
        self.work.clone()
    }

    async fn act<T: Send + 'static>(&self, act: impl FnOnce(&mut Runner) -> T + Send + 'static) -> Option<T> {
        let (told, done) = oneshot::channel();
        let work = self.work.clone();
        self.give(move |runner| {
            work.now(|now| now.is_acting = true);
            let done = act(runner);
            work.now(|now| {
                now.is_acting = false;
                now.ended = Some(Instant::now());
                now.held = runner.held();
                now.app = runner.app();
                now.sent = runner.sent();
            });
            let _ = told.send(done);
        });
        done.await.ok()
    }

    /// Whoever waits for it hears nothing when the hands have stopped.
    fn give(&self, job: impl FnOnce(&mut Runner) + Send + 'static) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Box::new(job));
        }
    }
}

impl Drop for Hands {
    fn drop(&mut self) {
        self.brake.pull();
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct PullOnDrop<'a>(Option<&'a Brake>);

impl Drop for PullOnDrop<'_> {
    fn drop(&mut self) {
        if let Some(brake) = self.0 {
            brake.pull();
        }
    }
}

/// What the hands are at, for any thread.
#[derive(Clone, Default)]
pub struct Work(Arc<Mutex<Now>>);

#[derive(Default)]
struct Now {
    is_acting: bool,
    ended: Option<Instant>,
    held: Vec<String>,
    app: Option<Process>,
    sent: Option<Sent>,
}

impl Work {
    /// When the hands were last at it: now, while they are. `None`: never.
    pub fn last(&self) -> Option<Instant> {
        self.now(|now| if now.is_acting { Some(Instant::now()) } else { now.ended })
    }

    /// Input that comes now may be the hands' own, and is no answer of the
    /// user.
    pub fn is_acting(&self) -> bool {
        self.last().is_some_and(|last| last.elapsed() < GRACE)
    }

    /// The keys and buttons that are down, as the brain is told of them.
    pub fn held(&self) -> Vec<String> {
        self.now(|now| now.held.clone())
    }

    /// The app behind the others that the last line went to.
    pub fn app(&self) -> Option<Process> {
        self.now(|now| now.app)
    }

    /// What a line sent last to a program in a terminal.
    pub fn sent(&self) -> Option<Sent> {
        self.now(|now| now.sent.clone())
    }

    fn now<T>(&self, look: impl FnOnce(&mut Now) -> T) -> T {
        look(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_lines::Button;
    use freefall_protocol::Mode;
    use freefall_system::testing::FakeDesk;
    use freefall_system::{OwnWindows, Point, Rect};

    use super::*;
    use crate::order::Action;
    use crate::plan::{Input, To};
    use crate::testing::{FakeFrames, FakePoster, FakeWorkspace};

    const DRIVE: Scope = Scope {
        mode: Mode::Drive,
        app: None,
        sees_itself: false,
    };

    fn hands() -> (Hands, FakePoster) {
        let sent = FakePoster::default();
        let poster = sent.clone();
        let make = move || {
            Runner::new(
                Arc::new(FakeDesk::new()),
                OwnWindows::default(),
                Box::new(poster),
                Box::new(FakeWorkspace::default()),
                Box::new(FakeFrames::default()),
            )
        };
        (Hands::start(make).unwrap(), sent)
    }

    fn drag() -> Order {
        let (from, to) = (Point::new(1.0, 1.0), Point::new(9.0, 9.0));
        Order::Act(Action::Drag { from, to })
    }

    /// The hands stand still in the middle of the next drag. Told once they are
    /// there, and they go on when the other end is dropped.
    fn halfway(sent: &FakePoster) -> (oneshot::Receiver<()>, Sender<()>) {
        let (told, are_there) = oneshot::channel();
        let (go_on, wait) = channel();
        let mut told = Some(told);
        sent.after(3, move || {
            let _ = told.take().map(|told| told.send(()));
            let _ = wait.recv();
        });
        (are_there, go_on)
    }

    fn is_up(sent: &[(Input, To)]) -> bool {
        matches!(sent.last(), Some((Input::Up { at, .. }, _)) if *at == Point::new(1.0, 1.0))
    }

    #[tokio::test]
    async fn an_order_is_done_and_everybody_knows_what_is_down() {
        let (hands, sent) = hands();
        assert!(!hands.work().is_acting());
        let done = hands.run(Order::Act(Action::Hold("shift")), DRIVE).await;
        assert!(done.unwrap().at.elapsed() < Duration::from_secs(5));
        assert_eq!(hands.work().held(), ["shift"]);
        assert!(hands.work().is_acting(), "its own events may still be on their way");
        assert_eq!(hands.let_go().await, ["shift"]);
        assert!(hands.work().held().is_empty());
        assert_eq!(sent.sent().len(), 2);
        assert!(hands.let_go().await.is_empty());
    }

    #[tokio::test]
    async fn everybody_knows_when_the_hands_were_last_at_it() {
        let (hands, sent) = hands();
        let work = hands.work();
        assert_eq!(work.last(), None);
        let (are_there, go_on) = halfway(&sent);
        let meanwhile = async {
            are_there.await.unwrap();
            let now = Instant::now();
            assert!(work.last().unwrap() >= now, "they still are");
            drop(go_on);
        };
        let (done, ()) = tokio::join!(hands.run(drag(), DRIVE), meanwhile);
        done.unwrap();
        let ended = work.last();
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert_eq!(work.last(), ended);
    }

    #[tokio::test]
    async fn everybody_knows_which_app_behind_the_others_gets_the_next_keys() {
        let desk = FakeDesk::new();
        desk.open_app(500, "Notes", "org.example.notes");
        desk.open_app(600, "Chat", "org.example.chat");
        desk.open_window(1, 500, Rect::new(0.0, 0.0, 100.0, 100.0));
        let make = move || {
            Runner::new(
                Arc::new(desk),
                OwnWindows::default(),
                Box::new(FakePoster::default()),
                Box::new(FakeWorkspace::default()),
                Box::new(FakeFrames::default()),
            )
        };
        let hands = Hands::start(make).unwrap();
        assert_eq!(hands.work().app(), None);
        let behind = Scope {
            mode: Mode::Background,
            ..DRIVE
        };
        let there = Order::Act(Action::Move(Point::new(5.0, 5.0)));
        hands.run(there, behind.clone()).await.unwrap();
        hands.let_go().await;
        assert_eq!(hands.work().app().unwrap().pid, 500, "also after a rest");
        hands.forget();
        let key = Order::Act(Action::Press(vec!["tab"]));
        hands.run(key, behind).await.unwrap();
        assert_eq!(hands.work().app().unwrap().pid, 600, "the one in front");
        hands.forget();
        let forgets = async {
            while hands.work().app().is_some() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), forgets).await.unwrap();
    }

    #[tokio::test]
    async fn orders_run_one_after_another() {
        let (hands, sent) = hands();
        let (dragged, held) = tokio::join!(
            hands.run(drag(), DRIVE),
            hands.run(Order::Act(Action::Hold("shift")), DRIVE)
        );
        assert!(dragged.is_ok() && held.is_ok(), "the end of one stops no other");
        assert_eq!(sent.sent().last(), Some(&(Input::KeyDown("shift"), To::System)));
    }

    #[tokio::test]
    async fn letting_go_does_not_wait_for_the_line_to_end() {
        let (hands, sent) = hands();
        let (are_there, go_on) = halfway(&sent);
        let (dragged, _) = tokio::join!(hands.run(drag(), DRIVE), async {
            are_there.await.unwrap();
            tokio::join!(biased; hands.let_go(), async { drop(go_on) })
        });
        assert_eq!(dragged.unwrap_err().error, "interrupted");
        assert!(is_up(&sent.sent()), "where the button went down");
    }

    #[tokio::test]
    async fn an_order_nobody_waits_for_stops() {
        let (hands, sent) = hands();
        let (are_there, go_on) = halfway(&sent);
        tokio::select! {
            _ = hands.run(drag(), DRIVE) => unreachable!("they stand still"),
            there = are_there => there.unwrap(),
        }
        drop(go_on);
        let click = Action::Click {
            at: Point::new(5.0, 5.0),
            button: Button::Left,
            count: 1,
        };
        assert!(hands.run(Order::Act(click), DRIVE).await.is_ok(), "the next one runs");
        let sent = sent.sent();
        assert!(sent.len() < 9 && is_up(&sent[..sent.len() - 3]));
    }

    #[tokio::test]
    async fn an_order_from_before_a_stop_never_starts() {
        let (hands, sent) = hands();
        let click = Action::Move(Point::new(5.0, 5.0));
        let first = hands.run(drag(), DRIVE);
        let second = hands.run(Order::Act(click), DRIVE);
        let (first, second, ()) = tokio::join!(first, second, async {
            hands.brake().pull();
        });
        assert!(first.is_err() && second.is_err());
        assert!(
            sent.sent()
                .iter()
                .all(|(input, _)| *input != Input::Move(Point::new(5.0, 5.0)))
        );
    }

    #[test]
    fn whatever_is_down_goes_up_at_the_end() {
        let (hands, sent) = hands();
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime
            .block_on(hands.run(Order::Act(Action::Hold("cmd")), DRIVE))
            .unwrap();
        drop(hands);
        assert_eq!(sent.sent().last(), Some(&(Input::KeyUp("cmd"), To::System)));
    }
}
