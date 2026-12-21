//! Who acts now. One at a time: a task, a line from Live, an answer the user
//! inserts or a command from another program.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use tokio::sync::Notify;

#[derive(Default)]
pub struct Floor {
    taken: Cell<bool>,
    /// Why whoever holds it has to stop.
    stop: RefCell<Option<String>>,
    /// Somebody waits until it is free, and nobody takes it before.
    clearing: Cell<usize>,
    news: Notify,
}

impl Floor {
    /// The one turn. `None`: something else has it.
    pub fn take(self: &Rc<Self>) -> Option<Turn> {
        if self.is_busy() {
            return None;
        }
        self.taken.set(true);
        Some(Turn(self.clone()))
    }

    pub fn is_busy(&self) -> bool {
        self.taken.get() || self.clearing.get() > 0
    }

    /// Whoever holds it has to stop now. It lets go when it is ready.
    pub fn interrupt(&self, why: &str) {
        if self.taken.get() {
            self.stop.borrow_mut().get_or_insert_with(|| why.to_owned());
            self.news.notify_waiters();
        }
    }

    /// Stop whoever holds it and wait until it has let go.
    pub async fn clear(&self, why: &str) {
        self.clearing.set(self.clearing.get() + 1);
        let _done = Clearing(self);
        self.interrupt(why);
        self.wait_until(|| (!self.taken.get()).then_some(())).await;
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
    }
}

/// The right to act, until it is dropped.
pub struct Turn(Rc<Floor>);

impl Turn {
    /// Returns why, once the holder has to stop.
    pub async fn stopped(&self) -> String {
        self.0.wait_until(|| self.0.stop.borrow().clone()).await
    }

    pub fn is_stopped(&self) -> bool {
        self.0.stop.borrow().is_some()
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.taken.set(false);
        self.0.stop.take();
        self.0.news.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::FutureExt;
    use futures_util::future::join;
    use tokio::time::{Instant, sleep};

    use super::*;

    #[test]
    fn one_at_a_time() {
        let floor = Rc::new(Floor::default());
        let turn = floor.take().unwrap();
        assert!(floor.is_busy() && floor.take().is_none());
        drop(turn);
        assert!(!floor.is_busy() && floor.take().is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn clearing_waits_until_the_holder_has_let_go() {
        let floor = Rc::new(Floor::default());
        let turn = floor.take().unwrap();
        let start = Instant::now();
        let holder = async {
            assert_eq!(turn.stopped().await, "the user said stop");
            assert!(turn.is_stopped());
            // It lets go of the mouse first.
            sleep(Duration::from_secs(1)).await;
            assert!(floor.take().is_none());
            drop(turn);
            assert!(floor.take().is_none(), "whoever cleared it goes first");
        };
        join(holder, floor.clear("the user said stop")).await;
        assert_eq!(start.elapsed().as_secs(), 1);
        let next = floor.take().unwrap();
        assert!(!next.is_stopped() && next.stopped().now_or_never().is_none());
    }

    #[tokio::test]
    async fn stopping_nobody_stops_nobody_later() {
        let floor = Rc::new(Floor::default());
        floor.interrupt("stop");
        floor.clear("stop").await;
        assert!(!floor.take().unwrap().is_stopped());
    }

    #[tokio::test]
    async fn giving_up_on_clearing_leaves_it_usable() {
        let floor = Rc::new(Floor::default());
        let turn = floor.take().unwrap();
        assert!(floor.clear("stop").now_or_never().is_none());
        drop(turn);
        assert!(floor.take().is_some());
    }

    #[tokio::test]
    async fn the_first_reason_counts() {
        let floor = Rc::new(Floor::default());
        let turn = floor.take().unwrap();
        floor.interrupt("Esc");
        floor.interrupt("the session ends");
        assert_eq!(turn.stopped().await, "Esc");
    }
}
