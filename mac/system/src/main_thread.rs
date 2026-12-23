//! What others want of the main thread, beside AppKit.

use std::cell::RefCell;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::task::{Context, Wake, Waker};
use std::time::Duration;

use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;

type Work = Pin<Box<dyn Future<Output = ()>>>;

thread_local! {
    /// Of the main thread: the ones that wait for something.
    static WAITING: RefCell<HashMap<u64, Work>> = RefCell::default();
}

/// Runs it until its end, a piece each time that what it waits for is there.
/// The main thread has to run its loop.
pub fn spawn_on_main(_: MainThreadMarker, work: impl Future<Output = ()> + 'static) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let task = LAST.fetch_add(1, Ordering::Relaxed);
    WAITING.with_borrow_mut(|waiting| waiting.insert(task, Box::pin(work)));
    let is_due = AtomicBool::new(false);
    Arc::new(Turn { task, is_due }).wake();
}

/// What AppKit says there, for another thread. The main one has to run its loop.
/// `None`: it is busy for longer than that.
pub fn ask_on_main<T: Send + 'static>(
    within: Duration,
    ask: impl FnOnce(MainThreadMarker) -> T + Send + 'static,
) -> Option<T> {
    let (tell, told) = mpsc::channel();
    DispatchQueue::main().exec_async(move || {
        if let Some(main) = MainThreadMarker::new() {
            // Nobody listens any more when it took too long.
            let _ = tell.send(ask(main));
        }
    });
    told.recv_timeout(within).ok()
}

struct Turn {
    task: u64,
    /// The main thread knows already.
    is_due: AtomicBool,
}

impl Wake for Turn {
    fn wake(self: Arc<Self>) {
        if !self.is_due.swap(true, Ordering::AcqRel) {
            DispatchQueue::main().exec_async(move || self.go_on());
        }
    }
}

impl Turn {
    fn go_on(self: Arc<Self>) {
        // What comes from now on needs another turn.
        self.is_due.store(false, Ordering::Release);
        // Out of the list meanwhile: it may start another one.
        let Some(mut work) = WAITING.with_borrow_mut(|waiting| waiting.remove(&self.task)) else {
            return;
        };
        let task = self.task;
        let waker = Waker::from(self);
        if work.as_mut().poll(&mut Context::from_waker(&waker)).is_pending() {
            WAITING.with_borrow_mut(|waiting| waiting.insert(task, work));
        }
    }
}
