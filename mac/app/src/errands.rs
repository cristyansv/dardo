//! What takes a while and nobody waits for.

use std::future::poll_fn;
use std::task::Poll;

use futures_util::StreamExt;
use futures_util::stream::{LocalBoxStream, Stream};

/// One of each kind at a time: a new one takes the place of the one before.
/// What comes of them is a `T`, each once or many times.
pub struct Errands<K, T>(Vec<(K, LocalBoxStream<'static, T>)>);

impl<K: PartialEq, T> Default for Errands<K, T> {
    fn default() -> Errands<K, T> {
        Errands(Vec::new())
    }
}

impl<K: PartialEq, T> Errands<K, T> {
    pub fn start(&mut self, kind: K, news: impl Stream<Item = T> + 'static) {
        self.cancel(&kind);
        self.0.push((kind, news.boxed_local()));
    }

    pub fn cancel(&mut self, kind: &K) {
        self.0.retain(|(other, _)| other != kind);
    }

    /// One that has just told its last news still is.
    pub fn is_under_way(&self, kind: &K) -> bool {
        self.0.iter().any(|(other, _)| other == kind)
    }

    /// Waits when there is none.
    pub async fn next(&mut self) -> T {
        poll_fn(|cx| {
            let mut found = Poll::Pending;
            self.0.retain_mut(|(_, news)| {
                if found.is_ready() {
                    return true;
                }
                match news.poll_next_unpin(cx) {
                    Poll::Ready(Some(news)) => {
                        found = Poll::Ready(news);
                        true
                    }
                    Poll::Ready(None) => false,
                    Poll::Pending => true,
                }
            });
            found
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::stream::{iter, once};
    use tokio::time::sleep;

    use super::*;
    use crate::testing::{is_waiting, soon};

    async fn after(ms: u64, word: &'static str) -> &'static str {
        sleep(Duration::from_millis(ms)).await;
        word
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_comes_first_is_told_first() {
        let mut errands = Errands::default();
        errands.start("slow", once(after(20, "slow")));
        errands.start("quick", once(after(10, "quick")));
        errands.start("many", iter(["one", "two"]));
        let mut told = vec![];
        for _ in 0..4 {
            told.push(soon(errands.next()).await);
        }
        assert_eq!(told, ["one", "two", "quick", "slow"]);
        assert!(is_waiting(errands.next()).await);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_new_one_takes_the_place_of_the_one_before() {
        let mut errands = Errands::default();
        errands.start("search", once(after(1, "old")));
        errands.start("search", once(after(5, "new")));
        assert_eq!(soon(errands.next()).await, "new");
        errands.start("search", once(after(5, "cancelled")));
        assert!(errands.is_under_way(&"search") && !errands.is_under_way(&"other"));
        errands.cancel(&"search");
        assert!(is_waiting(errands.next()).await && !errands.is_under_way(&"search"));
    }
}
