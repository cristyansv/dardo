//! Whether there is internet. The app knows, and the brain waits for it.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch::Sender;
use tokio::time::{Instant, timeout_at};

/// What the user reads and hears when there is none, in English and in Spanish.
pub const OFFLINE: [&str; 2] = [
    "No internet. I'll go on when it's back.",
    "Sin internet. Sigo en cuanto vuelva.",
];
/// Another network takes a moment to come. That is not worth a word, and what
/// is under way may well get through it.
pub const SURE: Duration = Duration::from_secs(2);

/// One for the app and all who think for it, on whatever thread they are. There
/// is internet until somebody says that there is none.
#[derive(Debug, Clone)]
pub struct Online(
    /// Since when there is none.
    Arc<Sender<Option<Instant>>>,
);

impl Online {
    pub fn is(&self) -> bool {
        self.0.borrow().is_none()
    }

    pub fn set(&self, is_there: bool) {
        self.0.send_if_modified(|gone| {
            let is_news = gone.is_some() == is_there;
            if is_news {
                *gone = (!is_there).then(Instant::now);
            }
            is_news
        });
    }

    /// Waits until there is.
    pub async fn comes(&self) {
        self.turns(true).await;
    }

    /// Waits until there has been none for [`SURE`].
    pub async fn goes(&self) {
        while let Some(since) = self.turns(false).await {
            if timeout_at(since + SURE, self.comes()).await.is_err() {
                return;
            }
        }
    }

    async fn turns(&self, is_there: bool) -> Option<Instant> {
        let mut news = self.0.subscribe();
        let news = news.wait_for(|gone| gone.is_none() == is_there).await;
        // It fails only once nobody could say it any more.
        news.map_or(None, |gone| *gone)
    }
}

impl Default for Online {
    fn default() -> Online {
        Online(Arc::new(Sender::new(None)))
    }
}

#[cfg(test)]
mod tests {
    use futures_util::future::join;
    use tokio::time::{Instant, sleep};

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn all_who_have_it_hear_when_it_goes_and_comes_back() {
        let app = Online::default();
        let brain = app.clone();
        assert!(brain.is(), "nobody said that there is none");
        let start = Instant::now();
        let hears = async {
            brain.comes().await;
            brain.goes().await;
            let went = start.elapsed().as_millis();
            brain.comes().await;
            (went, start.elapsed().as_millis())
        };
        let says = async {
            // The first time it is only another network.
            for (is_there, lasts) in [(true, 1000), (false, 1900), (true, 100), (false, 9000), (true, 0)] {
                app.set(is_there);
                assert_eq!(brain.is(), is_there);
                sleep(Duration::from_millis(lasts)).await;
            }
        };
        assert_eq!(join(hears, says).await.0, (5000, 12_000));
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_asks_later_does_not_wait_to_be_sure() {
        let online = Online::default();
        online.set(false);
        sleep(Duration::from_millis(1500)).await;
        // Saying it again is no news.
        online.set(false);
        for ms in [500, 0] {
            let start = Instant::now();
            online.goes().await;
            assert_eq!(start.elapsed().as_millis(), ms);
        }
    }
}
