//! Push to talk: start speech-to-text in the pause at the end of a request.
//!
//! People stop talking a few hundred milliseconds before they let go of the
//! keys. What was said until then is transcribed at once, and when nothing
//! but quiet follows, that transcript is the answer: the release does not wait
//! for a whole transcription. When they go on, it is thrown away.

use std::rc::Rc;

use freefall_kernel::{Job, Recognizer, SpeechError};

use crate::pause::{Pause, PauseWatch};
use crate::wake::wake;

/// Dropping it drops the run under way.
pub struct EarlyTranscriber {
    speech: Rc<dyn Recognizer>,
    rate: u32,
    watch: PauseWatch,
    recording: Vec<i16>,
    waking: Option<Job<()>>,
    /// Over everything that was said, as long as only quiet came after it.
    run: Option<Job<Result<String, SpeechError>>>,
}

impl EarlyTranscriber {
    pub fn new(speech: Rc<dyn Recognizer>, rate: u32) -> EarlyTranscriber {
        EarlyTranscriber {
            waking: Some(wake(speech.clone())),
            speech,
            rate,
            watch: PauseWatch::new(rate),
            recording: vec![],
            run: None,
        }
    }

    pub fn feed(&mut self, chunk: &[i16]) {
        self.recording.extend_from_slice(chunk);
        match self.watch.feed(chunk) {
            Some(Pause::Began) => {
                self.waking = None;
                self.run = Some(self.transcribe());
            }
            Some(Pause::Broken) => self.run = None,
            None => {}
        }
    }

    fn transcribe(&self) -> Job<Result<String, SpeechError>> {
        let (speech, rate) = (self.speech.clone(), self.rate);
        let samples = self.recording.as_slice().into();
        Job::spawn(async move { speech.transcribe(samples, rate).await })
    }

    /// The transcript when it covers everything that was said. `None`: the
    /// caller transcribes the whole recording, which also reports any error.
    pub async fn take(self) -> Option<String> {
        self.run?.await.ok().filter(|text| !text.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::future::pending;
    use std::time::Duration;

    use freefall_kernel::SpeechError;
    use freefall_kernel::speech::Samples;
    use freefall_kernel::testing::ScriptedRecognizer;
    use futures_util::future::LocalBoxFuture;
    use tokio::task::LocalSet;
    use tokio::time::sleep;

    use super::*;
    use crate::testing::{quiet, tone};

    const RATE: u32 = 24_000;

    fn speech(ms: u32) -> Vec<i16> {
        tone(RATE, ms, -18.0, 200.0)
    }

    /// Sound as it comes from a microphone, 20 ms at a time.
    async fn hear(early: &mut EarlyTranscriber, sounds: &[Vec<i16>]) {
        for chunk in sounds.concat().chunks(480) {
            early.feed(chunk);
            sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_transcript_made_in_the_pause_is_the_answer() {
        let model = ScriptedRecognizer::saying(["search for jev"]);
        model.delay.set(Duration::from_millis(90));
        let run = async {
            let mut early = EarlyTranscriber::new(model.clone(), RATE);
            hear(&mut early, &[speech(600), quiet(RATE, 400)]).await;
            early.take().await
        };
        assert_eq!(LocalSet::new().run_until(run).await.as_deref(), Some("search for jev"));
        // Once: the speech and the quiet that showed the pause.
        assert_eq!(*model.heard.borrow(), [720 * 24]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_model_wakes_while_they_talk_and_the_words_go_first() {
        for (wakes_in, warmed) in [(300, 1), (900, 0)] {
            let model = ScriptedRecognizer::saying(["search for jev"]);
            model.delay.set(Duration::from_millis(wakes_in));
            let run = async {
                let mut early = EarlyTranscriber::new(model.clone(), RATE);
                hear(&mut early, &[speech(600), quiet(RATE, 1500)]).await;
                early.take().await
            };
            let said = LocalSet::new().run_until(run).await;
            assert_eq!((said.as_deref(), model.warmed.get()), (Some("search for jev"), warmed));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn waits_for_a_run_that_is_not_done() {
        let model = ScriptedRecognizer::saying(["slow words"]);
        model.delay.set(Duration::from_secs(5));
        let run = async {
            let mut early = EarlyTranscriber::new(model.clone(), RATE);
            hear(&mut early, &[speech(600), quiet(RATE, 300)]).await;
            early.take().await
        };
        assert_eq!(LocalSet::new().run_until(run).await.as_deref(), Some("slow words"));
    }

    #[tokio::test(start_paused = true)]
    async fn words_after_the_pause_make_it_useless() {
        let model = ScriptedRecognizer::saying(["first half", "first half", "both halves"]);
        let run = async {
            let mut early = EarlyTranscriber::new(model.clone(), RATE);
            hear(&mut early, &[speech(600), quiet(RATE, 300), speech(400)]).await;
            assert_eq!(early.take().await, None);
            // With a second pause there is a second run, over all of it.
            let mut early = EarlyTranscriber::new(model.clone(), RATE);
            hear(
                &mut early,
                &[speech(600), quiet(RATE, 300), speech(400), quiet(RATE, 300)],
            )
            .await;
            early.take().await
        };
        assert_eq!(LocalSet::new().run_until(run).await.as_deref(), Some("both halves"));
        assert_eq!(*model.heard.borrow(), [720 * 24, 720 * 24, 1440 * 24]);
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_heard_or_a_failure_leaves_it_to_the_caller() {
        let failure = Err(SpeechError::Status(500));
        for (answer, sound) in [(Ok(""), speech(500)), (Ok("  "), speech(500)), (Err(()), speech(500))] {
            let model = ScriptedRecognizer::new([answer.map(String::from).or(failure.clone())]);
            let run = async {
                let mut early = EarlyTranscriber::new(model.clone(), RATE);
                hear(&mut early, &[sound, quiet(RATE, 300)]).await;
                early.take().await
            };
            assert_eq!(LocalSet::new().run_until(run).await, None);
            assert_eq!(model.heard.borrow().len(), 1);
        }
        let model = ScriptedRecognizer::saying(["words from nowhere"]);
        let run = async {
            let mut early = EarlyTranscriber::new(model.clone(), RATE);
            hear(&mut early, &[quiet(RATE, 2000)]).await;
            early.take().await
        };
        assert_eq!(LocalSet::new().run_until(run).await, None);
        assert!(model.heard.borrow().is_empty());
    }

    /// Never answers, and counts the requests still waiting.
    #[derive(Default)]
    struct Busy(Rc<Cell<usize>>);

    struct Waiting(Rc<Cell<usize>>);

    impl Drop for Waiting {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }

    impl Recognizer for Busy {
        fn name(&self) -> &str {
            "busy"
        }

        fn transcribe(&self, _: Samples, _: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
            Box::pin(async {
                self.0.set(self.0.get() + 1);
                let _waiting = Waiting(self.0.clone());
                pending().await
            })
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_useless_run_is_dropped_at_once() {
        LocalSet::new()
            .run_until(async {
                let waiting = Rc::new(Cell::new(0));
                let mut early = EarlyTranscriber::new(Rc::new(Busy(waiting.clone())), RATE);
                hear(&mut early, &[speech(600), quiet(RATE, 300)]).await;
                assert_eq!(waiting.get(), 1);
                hear(&mut early, &[speech(100)]).await;
                assert_eq!(waiting.get(), 0);
                hear(&mut early, &[quiet(RATE, 320)]).await;
                assert_eq!(waiting.get(), 1);
                drop(early); // the recording was thrown away
                sleep(Duration::from_millis(1)).await;
                assert_eq!(waiting.get(), 0);
            })
            .await;
    }
}
