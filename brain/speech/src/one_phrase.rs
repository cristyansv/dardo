//! The speech model while the user says one thing. It hears it again each time
//! that they pause and go on, and only the last time had all of it.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::SystemTime;

use freefall_kernel::phrases::{Phrase, Phrases};
use freefall_kernel::speech::Samples;
use freefall_kernel::{Recognizer, SpeechError};
use futures_util::future::LocalBoxFuture;
use tokio::time::Instant;

use crate::utterance::{clean_transcript, heard_speech};

/// Once nobody listens to it any more, the phrase is told as it was heard last.
pub struct OnePhrase {
    speech: Rc<dyn Recognizer>,
    phrases: Phrases,
    began: SystemTime,
    before: Samples,
    microphone: String,
    heard: RefCell<Option<Phrase>>,
}

impl OnePhrase {
    /// They begin now. `before`: the sound until then, which is not theirs.
    pub fn new(speech: Rc<dyn Recognizer>, phrases: Phrases, before: Samples) -> OnePhrase {
        OnePhrase {
            speech,
            began: SystemTime::now(),
            before,
            microphone: phrases.microphone(),
            phrases,
            heard: RefCell::default(),
        }
    }
}

impl Recognizer for OnePhrase {
    fn name(&self) -> &str {
        self.speech.name()
    }

    fn warm(&self) -> LocalBoxFuture<'_, Result<(), SpeechError>> {
        self.speech.warm()
    }

    /// What has no voice in it goes to no model.
    fn transcribe(&self, sound: Samples, rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        Box::pin(async move {
            let start = Instant::now();
            let words = match heard_speech(&sound, rate) {
                true => self.speech.transcribe(sound.clone(), rate).await,
                false => Ok(String::new()),
            };
            self.heard.replace(Some(Phrase {
                began: self.began,
                before: self.before.clone(),
                sound,
                rate,
                words: words.clone().map(|words| clean_transcript(&words)),
                took: start.elapsed(),
                microphone: self.microphone.clone(),
            }));
            words
        })
    }
}

impl Drop for OnePhrase {
    fn drop(&mut self) {
        if let Some(phrase) = self.heard.take() {
            self.phrases.tell(phrase);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_kernel::testing::ScriptedRecognizer;
    use futures_util::FutureExt;
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::*;
    use crate::testing::{quiet, tone};

    const RATE: u32 = 24_000;

    fn speech(ms: u32) -> Samples {
        tone(RATE, ms, -18.0, 200.0).into()
    }

    fn begin(speech: &Rc<ScriptedRecognizer>) -> (OnePhrase, UnboundedReceiver<Phrase>) {
        let phrases = Phrases::default();
        phrases.hear_with("AirPods".into());
        let told = phrases.follow();
        (OnePhrase::new(speech.clone(), phrases, [7, 7].into()), told)
    }

    #[tokio::test(start_paused = true)]
    async fn it_is_told_once_as_it_was_heard_last() {
        let model = ScriptedRecognizer::saying(["open", "(cough) open the mail"]);
        model.delay.set(Duration::from_millis(90));
        let (one, mut told) = begin(&model);
        assert_eq!(one.transcribe(speech(300), RATE).await.unwrap(), "open");
        // Whoever asked still cleans it.
        let all = speech(900);
        let words = one.transcribe(all.clone(), RATE).await.unwrap();
        assert_eq!(words, "(cough) open the mail");
        assert!(told.try_recv().is_err(), "they may go on");
        drop(one);
        let phrase = told.try_recv().unwrap();
        assert_eq!(phrase.words.unwrap(), "open the mail");
        assert!(phrase.sound == all && *phrase.before == [7, 7]);
        assert_eq!((phrase.rate, phrase.took), (RATE, Duration::from_millis(90)));
        assert_eq!(phrase.microphone, "AirPods");
        assert!(told.try_recv().is_err());
    }

    /// Did they speak too softly, or was it nobody? Only its sound can tell.
    #[tokio::test(start_paused = true)]
    async fn what_has_no_words_is_told_too() {
        let model = ScriptedRecognizer::new([Ok(String::new()), Err(SpeechError::TimedOut)]);
        for (sound, words, asked) in [
            (quiet(RATE, 900).into(), Ok(String::new()), 0),
            (speech(900), Ok(String::new()), 1),
            (speech(900), Err(SpeechError::TimedOut), 2),
        ] {
            let (one, mut told) = begin(&model);
            assert_eq!(one.transcribe(sound, RATE).await, words);
            drop(one);
            assert_eq!(told.try_recv().unwrap().words, words);
            assert_eq!(model.heard.borrow().len(), asked, "times the model was asked");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_nobody_waited_for_changes_nothing() {
        let model = ScriptedRecognizer::saying(["open", "open the"]);
        let (one, mut told) = begin(&model);
        one.transcribe(speech(300), RATE).await.unwrap();
        model.delay.set(Duration::from_millis(90));
        assert!(one.transcribe(speech(500), RATE).now_or_never().is_none());
        drop(one);
        assert_eq!(told.try_recv().unwrap().words.unwrap(), "open");
        let (one, mut told) = begin(&model);
        drop(one);
        assert!(told.try_recv().is_err(), "nobody heard anything of it");
    }
}
