//! Questions the app has not answered yet.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::timeout;

/// Answers on their way, by the name of their question.
pub struct Waiting<T>(RefCell<HashMap<String, oneshot::Sender<T>>>);

impl<T> Default for Waiting<T> {
    fn default() -> Waiting<T> {
        Waiting(RefCell::default())
    }
}

impl<T> Waiting<T> {
    /// Listen for the answer to a question that is about to go out.
    pub fn listen(&self, question: &str) -> Answer<'_, T> {
        let (sender, reply) = oneshot::channel();
        self.0.borrow_mut().insert(question.to_owned(), sender);
        Answer {
            waiting: self,
            question: question.to_owned(),
            reply,
        }
    }

    /// A question that has no answer yet.
    pub fn open(&self) -> Option<String> {
        self.0.borrow().keys().next().cloned()
    }

    /// An answer nobody waits for is dropped.
    pub fn answer(&self, question: &str, value: T) {
        if let Some(sender) = self.0.borrow_mut().remove(question) {
            let _ = sender.send(value);
        }
    }
}

/// Nobody waits any more once it is dropped.
pub struct Answer<'a, T> {
    waiting: &'a Waiting<T>,
    question: String,
    reply: oneshot::Receiver<T>,
}

impl<T> Answer<'_, T> {
    /// `None`: it did not come in time.
    pub async fn within(mut self, limit: Duration) -> Option<T> {
        timeout(limit, &mut self.reply).await.ok()?.ok()
    }
}

impl<T> Drop for Answer<'_, T> {
    fn drop(&mut self) {
        self.waiting.0.borrow_mut().remove(&self.question);
    }
}

#[cfg(test)]
mod tests {
    use futures_util::future::join;
    use tokio::time::{Instant, sleep};

    use super::*;

    const LIMIT: Duration = Duration::from_secs(30);

    #[tokio::test(start_paused = true)]
    async fn each_question_gets_its_own_answer() {
        let waiting = Waiting::default();
        let (first, second) = (waiting.listen("a"), waiting.listen("b"));
        let answers = async {
            sleep(Duration::from_secs(1)).await;
            waiting.answer("b", 2);
            waiting.answer("nobody", 3);
            waiting.answer("a", 1);
            waiting.answer("a", 9);
        };
        let ((a, b), ()) = join(join(first.within(LIMIT), second.within(LIMIT)), answers).await;
        assert_eq!((a, b), (Some(1), Some(2)));
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_waits_for_ever() {
        let waiting = Waiting::<()>::default();
        let start = Instant::now();
        assert_eq!(waiting.listen("a").within(LIMIT).await, None);
        assert_eq!(start.elapsed(), LIMIT);
        drop(waiting.listen("b"));
        assert!(waiting.0.borrow().is_empty());
    }
}
