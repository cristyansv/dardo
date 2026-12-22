//! From the open microphone to words, in the order they are said.
//!
//! The words are transcribed in the first short pause, before it is long
//! enough to say that the user has finished: when it does, they are ready.

use std::collections::VecDeque;
use std::future::pending;
use std::mem::take;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::speech::Samples;
use freefall_kernel::{Job, Recognizer, SpeechError};
use freefall_speech::{Pause, PauseWatch, Vad, Voice, clean_transcript, heard_speech, wake};

/// Of the microphone, in samples per second.
pub const RATE: u32 = 24_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// The user began to talk, or went on after a pause.
    Talking,
    /// What they said so far; nothing when it was only a noise. They may have
    /// finished.
    Paused(Result<String, SpeechError>),
    /// They had.
    Done,
}

pub struct Ears {
    speech: Rc<dyn Recognizer>,
    waking: Option<Job<()>>,
    vad: Vad,
    /// While somebody talks, unless nobody has to hear it.
    watch: Option<PauseWatch>,
    /// They paused, and what they said until then is or was transcribed.
    paused: bool,
    coming: VecDeque<Coming>,
}

enum Coming {
    Ready(Heard),
    Words(Job<Result<String, SpeechError>>),
}

impl Ears {
    /// The user has finished after `silence`.
    pub fn new(speech: Rc<dyn Recognizer>, silence: Duration) -> Ears {
        Ears {
            speech,
            waking: None,
            vad: Vad::new(RATE, silence),
            watch: None,
            paused: false,
            coming: VecDeque::new(),
        }
    }

    pub fn feed(&mut self, samples: &[i16]) {
        match self.vad.feed(samples) {
            Some(Voice::Started) => {
                self.waking = Some(wake(self.speech.clone()));
                self.coming.push_back(Coming::Ready(Heard::Talking));
                let mut watch = self.vad.pause_watch();
                watch.feed(self.vad.utterance());
                self.watch = Some(watch);
                self.paused = false;
            }
            Some(Voice::Ended(all)) => {
                if self.watch.take().is_none() {
                    return;
                }
                if !take(&mut self.paused) {
                    self.transcribe(all);
                }
                self.coming.push_back(Coming::Ready(Heard::Done));
            }
            None => match self.watch.as_mut().and_then(|watch| watch.feed(samples)) {
                Some(Pause::Began) => {
                    self.went_on();
                    self.transcribe(self.vad.utterance().into());
                    self.paused = true;
                }
                Some(Pause::Broken) => self.went_on(),
                None => {}
            },
        }
    }

    /// What was heard says it all, and nothing else is coming. What the user
    /// says from now on is something new.
    pub fn finish(&mut self) {
        self.vad.end();
        self.watch = None;
    }

    /// What was said until now is for nobody, and neither is the rest of a
    /// sentence that goes on: "delete it" is not what "do not delete it" means.
    pub fn forget(&mut self) {
        self.coming.clear();
        self.watch = None;
    }

    /// What was transcribed is not all of it. Nobody has to know when it was
    /// not told yet.
    fn went_on(&mut self) {
        if !take(&mut self.paused) {
            return;
        }
        if let Some(Coming::Words(_)) = self.coming.back() {
            self.coming.pop_back();
        } else {
            self.coming.push_back(Coming::Ready(Heard::Talking));
        }
    }

    fn transcribe(&mut self, samples: Samples) {
        self.waking = None;
        let speech = self.speech.clone();
        self.coming.push_back(Coming::Words(Job::spawn(async move {
            if !heard_speech(&samples, RATE) {
                return Ok(String::new());
            }
            speech
                .transcribe(samples, RATE)
                .await
                .map(|text| clean_transcript(&text))
        })));
    }

    /// Nothing is lost when this is dropped before it is ready.
    pub async fn next(&mut self) -> Heard {
        let heard = match self.coming.front_mut() {
            None => pending().await,
            Some(Coming::Ready(heard)) => heard.clone(),
            Some(Coming::Words(job)) => Heard::Paused(job.await),
        };
        self.coming.pop_front();
        heard
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{quiet, speech};
    use freefall_kernel::testing::ScriptedRecognizer;
    use futures_util::FutureExt;
    use tokio::task::LocalSet;
    use tokio::time::sleep;

    /// What is heard of the sounds, as they come from a microphone, and after
    /// how many milliseconds.
    async fn heard(ears: &mut Ears, sounds: &[Vec<i16>]) -> Vec<(Heard, u32)> {
        let listen = async {
            let mut all = vec![];
            for (i, chunk) in sounds.concat().chunks(480).enumerate() {
                ears.feed(chunk);
                sleep(Duration::from_millis(20)).await;
                while let Some(heard) = ears.next().now_or_never() {
                    all.push((heard, (i as u32 + 1) * 20));
                }
            }
            all
        };
        LocalSet::new().run_until(listen).await
    }

    async fn in_order(ears: &mut Ears, sounds: &[Vec<i16>]) -> Vec<Heard> {
        heard(ears, sounds).await.into_iter().map(|(heard, _)| heard).collect()
    }

    fn ears(speech: &Rc<ScriptedRecognizer>) -> Ears {
        Ears::new(speech.clone(), Duration::from_millis(500))
    }

    fn paused(words: &str) -> Heard {
        Heard::Paused(Ok(words.into()))
    }

    #[tokio::test(start_paused = true)]
    async fn the_words_are_there_before_the_silence_is_long_enough() {
        let model = ScriptedRecognizer::saying(["(cough) open the mail"]);
        model.delay.set(Duration::from_millis(90));
        assert_eq!(
            heard(&mut ears(&model), &[speech(600), quiet(800)]).await,
            [
                (Heard::Talking, 160),
                (paused("open the mail"), 800),
                (Heard::Done, 1100)
            ]
        );
        assert_eq!(model.heard.borrow().len(), 1, "it is transcribed once");
    }

    #[tokio::test(start_paused = true)]
    async fn the_model_wakes_when_they_begin_to_talk_and_the_words_go_first() {
        for (wakes_in, warmed) in [(300, 1), (900, 0)] {
            let model = ScriptedRecognizer::saying(["open the mail"]);
            model.delay.set(Duration::from_millis(wakes_in));
            let mut ears = ears(&model);
            assert_eq!(in_order(&mut ears, &[quiet(1000)]).await, []);
            assert_eq!(model.warmed.get(), 0, "nobody talks");
            in_order(&mut ears, &[speech(600), quiet(1500)]).await;
            assert_eq!((model.warmed.get(), model.heard.borrow().len()), (warmed, 1));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_comes_after_words_that_say_it_all_is_something_new() {
        let model = ScriptedRecognizer::saying(["louder", "a bit"]);
        let mut ears = ears(&model);
        assert_eq!(
            in_order(&mut ears, &[speech(600), quiet(200)]).await,
            [Heard::Talking, paused("louder")]
        );
        ears.finish();
        assert_eq!(
            in_order(&mut ears, &[quiet(100), speech(400), quiet(700)]).await,
            [Heard::Talking, paused("a bit"), Heard::Done]
        );
        let new = model.heard.borrow()[1];
        assert!(new < 24 * 800, "{new} samples");
    }

    #[tokio::test(start_paused = true)]
    async fn the_user_goes_on_after_a_pause() {
        let model = ScriptedRecognizer::saying(["open", "open the mail"]);
        let sounds = [speech(600), quiet(400), speech(400), quiet(800)];
        assert_eq!(
            in_order(&mut ears(&model), &sounds).await,
            [
                Heard::Talking,
                paused("open"),
                Heard::Talking,
                paused("open the mail"),
                Heard::Done
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn words_that_come_too_late_for_a_pause_are_never_told() {
        let model = ScriptedRecognizer::saying(["open the mail"]);
        model.delay.set(Duration::from_millis(300));
        let sounds = [speech(600), quiet(400), speech(400), quiet(800)];
        assert_eq!(
            in_order(&mut ears(&model), &sounds).await,
            [Heard::Talking, paused("open the mail"), Heard::Done]
        );
        assert_eq!(model.heard.borrow().len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_model_never_loses_what_is_said_meanwhile() {
        let model = ScriptedRecognizer::saying(["open the mail", "and answer it"]);
        model.delay.set(Duration::from_millis(1500));
        let sounds = [speech(600), quiet(600), speech(600), quiet(3000)];
        assert_eq!(
            in_order(&mut ears(&model), &sounds).await,
            [
                Heard::Talking,
                paused("open the mail"),
                Heard::Done,
                Heard::Talking,
                paused("and answer it"),
                Heard::Done,
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_failure_is_told_and_the_next_words_are_heard() {
        let model = ScriptedRecognizer::new([Err(SpeechError::Status(500)), Ok("hello".into())]);
        let sounds = [speech(600), quiet(800), speech(600), quiet(800)];
        let heard = in_order(&mut ears(&model), &sounds).await;
        assert_eq!(heard[1], Heard::Paused(Err(SpeechError::Status(500))));
        assert_eq!(heard[4], paused("hello"));
    }
}
