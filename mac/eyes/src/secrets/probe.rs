//! Questions to somebody who may hang, asked from somebody who must not.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use objc2::rc::autoreleasepool;

use crate::hurried;

pub(crate) struct Probe<Q, A> {
    questions: Sender<Q>,
    answers: Receiver<A>,
    /// Nobody waits any more for the last answer, and it has not come.
    is_stuck: bool,
}

impl<Q: Send + 'static, A: Send + 'static> Probe<Q, A> {
    /// `answer` runs on a thread of its own.
    pub fn new(mut answer: impl FnMut(Q) -> A + Send + 'static) -> Probe<Q, A> {
        let (questions, asked) = channel();
        let (answered, answers) = channel();
        // Without a thread no question is ever answered.
        let _ = hurried::spawn("keys", move || {
            for question in asked {
                let answer = autoreleasepool(|_| answer(question));
                if answered.send(answer).is_err() {
                    return;
                }
            }
        });
        Probe {
            questions,
            answers,
            is_stuck: false,
        }
    }

    /// The answer, and how long it took.
    pub fn time(&mut self, question: Q, patience: Duration) -> (Option<A>, Duration) {
        let asked = Instant::now();
        let answer = self.ask(question, patience);
        (answer, asked.elapsed())
    }

    /// `None`: no answer in that time. While that one is still to come, no
    /// other question waits at all.
    fn ask(&mut self, question: Q, patience: Duration) -> Option<A> {
        if self.is_stuck {
            // It is about a moment that has passed.
            self.answers.try_recv().ok()?;
        }
        self.questions.send(question).ok()?;
        let answer = self.answers.recv_timeout(patience).ok();
        self.is_stuck = answer.is_none();
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn a_question_that_hangs_holds_nobody_up() {
        let (release, released) = channel::<()>();
        let (returned, has_returned) = channel::<()>();
        let mut probe = Probe::new(move |question: i32| {
            if question < 0 {
                released.recv().unwrap();
                returned.send(()).unwrap();
            }
            question * 2
        });
        assert_eq!(probe.ask(21, LONG), Some(42));
        assert_eq!(probe.ask(-1, Duration::from_millis(1)), None);
        assert_eq!(probe.ask(3, LONG), None, "at once: the other is still stuck");
        release.send(()).unwrap();
        has_returned.recv().unwrap();
        let answer = std::iter::repeat_with(|| probe.ask(4, LONG)).flatten().next();
        assert_eq!(answer, Some(8), "never the late answer to an old question");
    }

    #[test]
    fn it_says_how_long_an_answer_took() {
        const WORK: Duration = Duration::from_millis(30);
        let mut probe = Probe::new(|()| std::thread::sleep(WORK));
        let (answer, took) = probe.time((), LONG);
        assert!(answer.is_some() && took >= WORK, "{took:?}");
    }
}
