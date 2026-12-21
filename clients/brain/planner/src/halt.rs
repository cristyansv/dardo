//! Two ways to stop: the whole run, or only the turn under way.

use std::cell::{Cell, RefCell};

use tokio::sync::Notify;

#[derive(Debug, Default)]
pub struct Halt {
    stopped: RefCell<Option<String>>,
    turn_over: Cell<bool>,
    news: Notify,
}

impl Halt {
    /// End the run. The first reason is the one the user hears.
    pub fn stop(&self, why: &str) {
        self.stopped.borrow_mut().get_or_insert_with(|| why.to_owned());
        self.news.notify_waiters();
    }

    /// Skip the rest of this turn and plan again on the new screen.
    pub fn end_turn(&self) {
        self.turn_over.set(true);
        self.news.notify_waiters();
    }

    /// Start the next turn. True when the last one was cut short.
    pub fn new_turn(&self) -> bool {
        self.turn_over.replace(false)
    }

    pub fn stopped(&self) -> Option<String> {
        self.stopped.borrow().clone()
    }

    /// Nothing more of this turn may run.
    pub fn is_set(&self) -> bool {
        self.turn_over.get() || self.stopped.borrow().is_some()
    }

    /// Returns the reason once the run has to end.
    pub async fn stop_asked(&self) -> String {
        self.wait_until(|| self.stopped()).await
    }

    /// Returns once nothing more of this turn may run.
    pub async fn asked(&self) {
        self.wait_until(|| self.is_set().then_some(())).await;
    }

    async fn wait_until<T>(&self, ready: impl Fn() -> Option<T>) -> T {
        loop {
            // Listen before looking, so a stop cannot land in the gap.
            let news = self.news.notified();
            if let Some(value) = ready() {
                return value;
            }
            news.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;

    #[tokio::test]
    async fn a_stop_ends_the_turn_too_and_keeps_its_first_reason() {
        let halt = Halt::default();
        assert!(!halt.is_set() && halt.asked().now_or_never().is_none());
        halt.stop("the user said stop");
        halt.stop("command failed");
        assert_eq!(halt.stop_asked().await, "the user said stop");
        halt.asked().await;
        assert!(!halt.new_turn() && halt.is_set());
    }

    #[tokio::test]
    async fn the_end_of_a_turn_is_not_a_stop() {
        let halt = Halt::default();
        let ((), ()) = futures_util::future::join(halt.asked(), async { halt.end_turn() }).await;
        assert!(halt.stop_asked().now_or_never().is_none());
        assert!(halt.new_turn() && !halt.new_turn() && !halt.is_set());
    }
}
