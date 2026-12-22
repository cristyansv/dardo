//! From the open microphone to words, in the order they are said.
//!
//! The words are transcribed in the first short pause, before it is long
//! enough to say that the user has finished: when it does, they are ready.
//! When somebody goes on for long, the first part of it is transcribed for
//! good, and only the rest in every pause.

use std::collections::VecDeque;
use std::future::pending;
use std::mem::take;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::speech::Samples;
use freefall_kernel::{Job, Recognizer, SpeechError};
use freefall_speech::{AGAIN, Pause, PauseWatch, Vad, Voice, clean_transcript, heard_speech, join, wake};
use futures_util::future::{FutureExt, Shared};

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
    /// A lone word is told when nothing comes after it: a cough can begin like
    /// one.
    pub is_patient: bool,
    speech: Rc<dyn Recognizer>,
    waking: Option<Job<()>>,
    vad: Vad,
    /// While somebody talks, unless nobody has to hear it.
    watch: Option<PauseWatch>,
    /// The first part of what they say, when it is long.
    before: Option<Shared<Job<Words>>>,
    /// They paused, and what they said until then is or was transcribed.
    paused: bool,
    coming: VecDeque<Coming>,
}

type Words = Result<String, SpeechError>;

enum Coming {
    Ready(Heard),
    Words(Job<Words>),
}

impl Ears {
    /// The user has finished after `silence`.
    pub fn new(speech: Rc<dyn Recognizer>, silence: Duration) -> Ears {
        Ears {
            is_patient: false,
            speech,
            waking: None,
            vad: Vad::new(RATE, silence),
            watch: None,
            before: None,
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
                self.before = None;
                self.paused = false;
            }
            Some(Voice::Part(part)) => {
                if self.watch.is_some() {
                    self.before = Some(self.words(part).shared());
                }
                self.look_for_a_pause(samples);
            }
            Some(Voice::Ended(rest)) => {
                if self.watch.take().is_none() {
                    return;
                }
                if !take(&mut self.paused) {
                    self.transcribe(rest);
                }
                self.coming.push_back(Coming::Ready(Heard::Done));
            }
            None => self.look_for_a_pause(samples),
        }
    }

    fn look_for_a_pause(&mut self, samples: &[i16]) {
        match self.watch.as_mut().and_then(|watch| watch.feed(samples)) {
            Some(Pause::Began) => {
                self.went_on();
                self.transcribe(self.vad.utterance().into());
                self.paused = true;
            }
            Some(Pause::Broken) => self.went_on(),
            None => {}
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
        if let Some(Coming::Words(_) | Coming::Ready(Heard::Paused(_))) = self.coming.back() {
            self.coming.pop_back();
        } else {
            self.coming.push_back(Coming::Ready(Heard::Talking));
        }
    }

    fn transcribe(&mut self, samples: Samples) {
        self.waking = None;
        let words = self.words(samples);
        self.coming.push_back(Coming::Words(words));
    }

    /// All they said in one go until the end of `samples`.
    fn words(&self, samples: Samples) -> Job<Words> {
        let (speech, before) = (self.speech.clone(), self.before.clone());
        Job::spawn(async move {
            let Some(before) = before else {
                return words_in(&*speech, samples).await;
            };
            let before = before.await?;
            let rest = words_in(&*speech, samples.clone()).await?;
            if let Some(all) = join(&before, &rest) {
                return Ok(all);
            }
            let again = AGAIN.as_secs() as usize * RATE as usize;
            let rest = words_in(&*speech, samples[again..].into()).await?;
            Ok(format!("{before} {rest}").trim().to_owned())
        })
    }

    /// Nothing is lost when this is dropped before it is ready.
    pub async fn next(&mut self) -> Heard {
        let heard = loop {
            let may_go_on = self.is_patient && self.coming.len() == 1;
            match self.coming.front_mut() {
                Some(Coming::Words(job)) => {
                    let said = Heard::Paused(job.await);
                    self.coming[0] = Coming::Ready(said);
                }
                Some(Coming::Ready(heard)) if !(may_go_on && is_a_word(heard)) => break heard.clone(),
                _ => pending().await,
            }
        };
        self.coming.pop_front();
        heard
    }
}

fn is_a_word(heard: &Heard) -> bool {
    matches!(heard, Heard::Paused(Ok(words)) if !words.is_empty() && !words.contains(' '))
}

async fn words_in(speech: &dyn Recognizer, samples: Samples) -> Words {
    match heard_speech(&samples, RATE) {
        true => Ok(clean_transcript(&speech.transcribe(samples, RATE).await?)),
        false => Ok(String::new()),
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

    /// They read a long text aloud. Only its first part is transcribed for good,
    /// and what follows belongs to it.
    #[tokio::test(start_paused = true)]
    async fn who_goes_on_for_long_is_heard_as_one() {
        let model = ScriptedRecognizer::saying([
            "type one two three.",
            "type one two three.",
            "one two three four",
            "something else",
            "five",
        ]);
        let mut ears = ears(&model);
        // The first part is over while the second pause begins.
        let sounds = [
            speech(12_000),
            quiet(300),
            speech(7_580),
            quiet(300),
            speech(2_000),
            quiet(800),
        ];
        assert_eq!(
            heard(&mut ears, &sounds).await,
            [
                (Heard::Talking, 160),
                (paused("type one two three."), 12_120),
                (Heard::Talking, 12_340),
                (paused("type one two three four"), 20_020),
                (Heard::Talking, 20_200),
                // The two parts have nothing in common.
                (paused("type one two three. five"), 22_320),
                (Heard::Done, 22_680)
            ]
        );
        let seconds: Vec<_> = model.heard.borrow().iter().map(|samples| samples / 24_000).collect();
        assert_eq!(seconds, [12, 12, 11, 14, 10]);
    }

    #[tokio::test(start_paused = true)]
    async fn what_was_said_long_before_is_not_heard_again() {
        let model = ScriptedRecognizer::saying(["one two three", "one two three four", "close it"]);
        let mut ears = ears(&model);
        let long = [speech(21_000), quiet(800)];
        let heard = [Heard::Talking, paused("one two three four"), Heard::Done];
        assert_eq!(in_order(&mut ears, &long).await, heard);
        let heard = [Heard::Talking, paused("close it"), Heard::Done];
        assert_eq!(in_order(&mut ears, &[speech(1000), quiet(800)]).await, heard);
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_transcribes_the_rest_of_a_long_text_that_was_stopped() {
        let model = ScriptedRecognizer::saying([]);
        let mut ears = ears(&model);
        assert_eq!(in_order(&mut ears, &[speech(5000)]).await, [Heard::Talking]);
        ears.forget();
        assert_eq!(in_order(&mut ears, &[speech(20_000), quiet(800)]).await, []);
        assert!(model.heard.borrow().is_empty());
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
    async fn a_lone_word_can_wait_for_what_comes_after_it() {
        let two_bursts = [speech(300), quiet(300), speech(300), quiet(800)];
        for (words, told) in [
            (["What?", "(cough)"], vec![""]),
            (["Wait", "wait, go back"], vec!["wait, go back"]),
            (["go back", "go back, please"], vec!["go back", "go back, please"]),
        ] {
            let mut ears = ears(&ScriptedRecognizer::saying(words));
            ears.is_patient = true;
            let mut all = in_order(&mut ears, &two_bursts).await;
            assert_eq!(all.pop(), Some(Heard::Done));
            let wanted: Vec<_> = told
                .into_iter()
                .flat_map(|words| [Heard::Talking, paused(words)])
                .collect();
            assert_eq!(all, wanted);
        }
        let mut ears = ears(&ScriptedRecognizer::saying(["back"]));
        ears.is_patient = true;
        assert_eq!(
            heard(&mut ears, &[speech(600), quiet(800)]).await,
            [(Heard::Talking, 160), (paused("back"), 1100), (Heard::Done, 1100)]
        );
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
