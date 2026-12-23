//! Work beside the one task that does everything else.

use std::future::Future;
use std::pin::{Pin, pin};
use std::task::{Context, Poll};

use futures_util::future::{Either, select};
use tokio::sync::Notify;
use tokio::task::{JoinHandle, spawn_blocking, spawn_local};

/// Do heavy work on another thread, so the brain keeps listening meanwhile.
/// The work goes on to its end even when nobody waits for it any more.
pub async fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match spawn_blocking(work).await {
        Ok(value) => value,
        Err(e) => std::panic::resume_unwind(e.into_panic()),
    }
}

/// Do `work` unless `stop` comes first; then `work` is dropped where it was.
/// When both are ready it is a stop.
pub async fn unless<S, T>(stop: impl Future<Output = S>, work: impl Future<Output = T>) -> Result<T, S> {
    match select(pin!(stop), pin!(work)).await {
        Either::Left((why, _)) => Err(why),
        Either::Right((done, _)) => Ok(done),
    }
}

/// Returns what `ready` does, once that is something. `news`: whoever changes
/// what it looks at tells everybody who waits there.
pub async fn wait_until<T>(news: &Notify, ready: impl Fn() -> Option<T>) -> T {
    loop {
        // Listen before looking, so nothing can happen in the gap.
        let told = news.notified();
        if let Some(value) = ready() {
            return value;
        }
        told.await;
    }
}

/// Work that goes on beside its owner. Await it for its result; drop it to
/// cancel it. Only inside a `LocalSet`, where the whole brain runs.
#[derive(Debug)]
#[must_use = "dropping a job cancels it"]
pub struct Job<T>(JoinHandle<T>);

impl<T: 'static> Job<T> {
    pub fn spawn(work: impl Future<Output = T> + 'static) -> Job<T> {
        Job(spawn_local(work))
    }

    pub fn is_finished(&self) -> bool {
        self.0.is_finished()
    }
}

impl<T> Future for Job<T> {
    type Output = T;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        pin!(&mut self.0).poll(cx).map(|done| match done {
            Ok(value) => value,
            // Only the owner cancels it, and the owner is awaiting it here.
            Err(e) => std::panic::resume_unwind(e.into_panic()),
        })
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    use tokio::task::LocalSet;
    use tokio::time::sleep;

    #[tokio::test(start_paused = true)]
    async fn a_stop_wins_over_work_that_is_ready_too() {
        let after = |ms, value: &'static str| async move {
            sleep(Duration::from_millis(ms)).await;
            value
        };
        assert_eq!(unless(after(2, "stop"), after(1, "work")).await, Ok("work"));
        assert_eq!(unless(after(1, "stop"), after(2, "work")).await, Err("stop"));
        assert_eq!(unless(async { "stop" }, async { "work" }).await, Err("stop"));
    }

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn runs_beside_its_owner_until_it_is_dropped() {
        LocalSet::new()
            .run_until(async {
                let count = Rc::new(Cell::new(0));
                let ticks = count.clone();
                let ticking = Job::spawn(async move {
                    loop {
                        sleep(Duration::from_secs(1)).await;
                        ticks.set(ticks.get() + 1);
                    }
                });
                assert_eq!(Job::spawn(async { 7 }).await, 7);
                sleep(Duration::from_millis(3500)).await;
                drop::<Job<()>>(ticking);
                sleep(Duration::from_secs(9)).await;
                assert_eq!(count.get(), 3);
            })
            .await;
    }
}
