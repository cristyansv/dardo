//! A task that ends when its owner lets go of it.

use std::future::Future;
use std::pin::{Pin, pin};
use std::task::{Context, Poll};

use tokio::task::{JoinHandle, spawn_local};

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
