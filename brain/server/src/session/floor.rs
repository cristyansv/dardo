//! Who acts now. One at a time: a task, a line from Live, an answer the user
//! inserts or a command from another program.

use std::cell::Cell;
use std::rc::Rc;

use tokio::sync::Notify;

use super::trace::Trace;

/// Why whoever acts has to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The user asked for something else. What stops may go on after that.
    MadeRoom,
    /// It does not go on, and this is why.
    ForGood(&'static str),
}

impl Stop {
    pub fn as_str(self) -> &'static str {
        match self {
            Stop::MadeRoom => "the user asked for something else",
            Stop::ForGood(why) => why,
        }
    }
}

impl From<&'static str> for Stop {
    fn from(why: &'static str) -> Stop {
        Stop::ForGood(why)
    }
}

pub struct Floor {
    /// What to do when a turn ends and nobody waits for that.
    at_rest: Box<dyn Fn()>,
    taken: Cell<bool>,
    /// Why whoever holds it has to stop.
    stop: Cell<Option<Stop>>,
    /// Somebody waits until it is free, and nobody takes it before.
    clearing: Cell<usize>,
    news: Notify,
}

impl Floor {
    pub fn new(at_rest: impl Fn() + 'static) -> Floor {
        Floor {
            at_rest: Box::new(at_rest),
            taken: Cell::default(),
            stop: Cell::default(),
            clearing: Cell::default(),
            news: Notify::new(),
        }
    }

    /// The one turn. `None`: something else has it.
    pub fn take(self: &Rc<Self>) -> Option<Turn> {
        self.take_for(Trace::default())
    }

    /// The same, to do what the user ordered.
    pub fn take_for(self: &Rc<Self>, trace: Trace) -> Option<Turn> {
        if self.is_busy() {
            return None;
        }
        self.taken.set(true);
        let floor = self.clone();
        Some(Turn { floor, trace })
    }

    pub fn is_busy(&self) -> bool {
        self.taken.get() || self.clearing.get() > 0
    }

    /// Whoever holds it has to stop now. It lets go when it is ready.
    pub fn interrupt(&self, why: impl Into<Stop>) {
        if self.taken.get() {
            self.stop.set(self.stop.get().or(Some(why.into())));
            self.news.notify_waiters();
        }
    }

    /// Stop whoever holds it and wait until it has let go.
    pub async fn clear(&self, why: impl Into<Stop>) {
        self.clearing.set(self.clearing.get() + 1);
        let _done = Clearing(self);
        self.interrupt(why);
        self.wait_until(|| (!self.taken.get()).then_some(())).await;
    }

    /// Once nobody has it, and nobody waits for it.
    pub async fn is_free(&self) {
        self.wait_until(|| (!self.is_busy()).then_some(())).await;
    }

    async fn wait_until<T>(&self, ready: impl Fn() -> Option<T>) -> T {
        loop {
            // Listen before looking, so nothing can happen in the gap.
            let news = self.news.notified();
            if let Some(value) = ready() {
                return value;
            }
            news.await;
        }
    }
}

struct Clearing<'a>(&'a Floor);

impl Drop for Clearing<'_> {
    fn drop(&mut self) {
        self.0.clearing.set(self.0.clearing.get() - 1);
        self.0.news.notify_waiters();
    }
}

/// The right to act, until it is dropped.
pub struct Turn {
    floor: Rc<Floor>,
    trace: Trace,
}

impl Turn {
    /// Returns why, once the holder has to stop.
    pub async fn stopped(&self) -> Stop {
        self.floor.wait_until(|| self.stop()).await
    }

    /// Why the holder has to stop, if it has to.
    pub fn stop(&self) -> Option<Stop> {
        self.floor.stop.get()
    }

    pub fn trace(&self) -> &Trace {
        &self.trace
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.floor.taken.set(false);
        self.floor.stop.take();
        // Whoever waits for it goes on from there.
        if self.floor.clearing.get() == 0 {
            (self.floor.at_rest)();
        }
        self.floor.news.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::FutureExt;
    use futures_util::future::join;
    use tokio::time::{Instant, sleep};

    use super::*;

    fn floor() -> Rc<Floor> {
        Rc::new(Floor::new(|| ()))
    }

    #[test]
    fn one_at_a_time() {
        let floor = floor();
        let turn = floor.take().unwrap();
        assert!(floor.is_busy() && floor.take().is_none());
        drop(turn);
        assert!(!floor.is_busy() && floor.take().is_some());
    }

    #[tokio::test]
    async fn rests_after_a_turn_unless_somebody_waits_for_its_end() {
        let rests = Rc::new(Cell::new(0));
        let count = rests.clone();
        let floor = Rc::new(Floor::new(move || count.set(count.get() + 1)));
        drop(floor.take());
        assert_eq!(rests.get(), 1);
        let turn = floor.take().unwrap();
        floor.interrupt("Live ended");
        drop(turn);
        assert_eq!(rests.get(), 2);
        let turn = floor.take().unwrap();
        join(floor.clear("the user said stop"), async { drop(turn) }).await;
        assert_eq!(rests.get(), 2, "they go on from there");
    }

    #[tokio::test(start_paused = true)]
    async fn clearing_waits_until_the_holder_has_let_go() {
        let floor = floor();
        let turn = floor.take().unwrap();
        let start = Instant::now();
        let holder = async {
            assert_eq!(turn.stopped().await, "the user said stop".into());
            // It lets go of the mouse first.
            sleep(Duration::from_secs(1)).await;
            assert!(floor.take().is_none());
            drop(turn);
            assert!(floor.take().is_none(), "whoever cleared it goes first");
        };
        join(holder, floor.clear("the user said stop")).await;
        assert_eq!(start.elapsed().as_secs(), 1);
        let next = floor.take().unwrap();
        assert!(next.stopped().now_or_never().is_none());
    }

    #[tokio::test]
    async fn stopping_nobody_stops_nobody_later() {
        let floor = floor();
        floor.interrupt("stop");
        floor.clear("stop").await;
        assert!(floor.take().unwrap().stopped().now_or_never().is_none());
    }

    #[tokio::test]
    async fn giving_up_on_clearing_leaves_it_usable() {
        let floor = floor();
        let turn = floor.take().unwrap();
        assert!(floor.clear("stop").now_or_never().is_none());
        drop(turn);
        assert!(floor.take().is_some());
    }

    #[tokio::test]
    async fn the_first_reason_counts() {
        let floor = floor();
        let turn = floor.take().unwrap();
        floor.interrupt("Esc");
        floor.interrupt("the session ends");
        assert_eq!(turn.stopped().await, "Esc".into());
    }
}
