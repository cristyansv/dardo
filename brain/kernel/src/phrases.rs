//! What the user says, one phrase after another, for whoever records it.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::speech::{Samples, SpeechError};

/// What they said in one go, and what the speech model made of it. It cannot be
/// printed: what they say is in no log.
#[derive(Clone)]
pub struct Phrase {
    pub began: SystemTime,
    /// The sound just before it, which the model did not get.
    pub before: Samples,
    /// All that the model got.
    pub sound: Samples,
    /// Of both, in samples a second.
    pub rate: u32,
    /// Empty when it took it for a noise.
    pub words: Result<String, SpeechError>,
    /// How long it took for them.
    pub took: Duration,
    /// The name of the microphone.
    pub microphone: String,
}

/// From whoever hears the user to whoever records them. As with
/// [`Words`](crate::config::Words), all who have it have the same one.
#[derive(Clone, Default)]
pub struct Phrases(Arc<Mutex<Way>>);

#[derive(Default)]
struct Way {
    /// `None`: nobody ever recorded anything.
    told: Option<UnboundedSender<Phrase>>,
    microphone: String,
}

impl Phrases {
    fn way(&self) -> MutexGuard<'_, Way> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Each that ends from now on, until this is dropped or somebody else
    /// follows them.
    pub fn follow(&self) -> UnboundedReceiver<Phrase> {
        let (told, phrases) = unbounded_channel();
        self.way().told = Some(told);
        phrases
    }

    /// It is gone at once when nobody follows them.
    pub fn tell(&self, phrase: Phrase) {
        if let Some(told) = &self.way().told {
            let _ = told.send(phrase);
        }
    }

    /// The name of the one they talk into from now on.
    pub fn hear_with(&self, microphone: String) {
        self.way().microphone = microphone;
    }

    pub fn microphone(&self) -> String {
        self.way().microphone.clone()
    }
}

/// The microphone can have the name of the user.
impl fmt::Debug for Phrases {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Phrases")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrase(words: &str) -> Phrase {
        Phrase {
            began: SystemTime::UNIX_EPOCH,
            before: [].into(),
            sound: [1, 2].into(),
            rate: 24_000,
            words: Ok(words.into()),
            took: Duration::ZERO,
            microphone: String::new(),
        }
    }

    #[test]
    fn only_who_follows_them_gets_them_and_only_meanwhile() {
        let phrases = Phrases::default();
        let brain = phrases.clone();
        brain.tell(phrase("before"));
        let mut followed = phrases.follow();
        brain.tell(phrase("open the mail"));
        brain.tell(phrase("close it"));
        let mut words = || followed.try_recv().ok().map(|phrase| phrase.words.unwrap());
        assert_eq!(words().as_deref(), Some("open the mail"));
        assert_eq!(words().as_deref(), Some("close it"));
        assert_eq!(words(), None);
        drop(followed);
        brain.tell(phrase("meanwhile"));
        assert!(phrases.follow().try_recv().is_err());
    }

    #[test]
    fn a_brain_knows_the_microphone_of_the_app() {
        let phrases = Phrases::default();
        let brain = phrases.clone();
        assert_eq!(brain.microphone(), "");
        phrases.hear_with("AirPods".into());
        assert_eq!(brain.microphone(), "AirPods");
    }
}
