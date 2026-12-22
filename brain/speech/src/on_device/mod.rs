//! Speech models that run on this computer.

mod catalog;
#[cfg(feature = "engine")]
mod engine;
#[cfg(not(feature = "engine"))]
#[path = "no_engine.rs"]
mod engine;
mod language;
mod store;

use freefall_kernel::config::Env;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Recognizer, SpeechError};
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;

pub use catalog::{HOW_TO_GET_ONE, MODELS, NoSuchModel, SpeechModel, find};
pub use store::{Store, StoreError};

/// Speech-to-text by a model on this computer.
pub struct OnDevice {
    model: &'static SpeechModel,
    store: Store,
    languages: Vec<&'static str>,
}

impl OnDevice {
    /// `language` is a code such as `es`, or empty.
    pub fn new(model: &'static SpeechModel, language: &str, env: &Env) -> OnDevice {
        OnDevice {
            model,
            store: Store::new(env),
            languages: language::choose(model, language, env),
        }
    }
}

impl Recognizer for OnDevice {
    fn name(&self) -> &str {
        self.model.spec
    }

    fn warm(&self) -> LocalBoxFuture<'_, Result<(), SpeechError>> {
        engine::warm(self.model, &self.store, &self.languages).boxed_local()
    }

    fn transcribe(&self, samples: Samples, rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        engine::transcribe(self.model, &self.store, samples, rate, &self.languages).boxed_local()
    }
}

#[cfg(all(test, feature = "engine"))]
mod tests {
    use super::*;
    use crate::testing::recorded;

    /// `cargo test -p freefall-speech -- --ignored`
    #[tokio::test]
    #[ignore = "needs a downloaded speech model"]
    async fn the_downloaded_models_understand_recorded_speech() {
        let env = Env::from_process();
        let store = Store::new(&env);
        let models: Vec<_> = MODELS.iter().filter(|model| store.has(model)).collect();
        assert!(!models.is_empty(), "there is none in {store:?}");
        for model in models {
            for (clip, language, said) in [
                ("en_open_type", "en", "Open the notes fixture and type hello."),
                ("fr_open_type", "fr", "Ouvre les notes et tape bonjour."),
                ("cough", "en", ""),
            ] {
                let one = OnDevice::new(model, language, &env);
                let both = OnDevice {
                    languages: vec!["fr", "en"],
                    ..OnDevice::new(model, "", &env)
                };
                for speech in [one, both] {
                    let text = speech.transcribe(recorded(clip).into(), 16_000).await.unwrap();
                    assert_eq!(text, said, "{}, {clip}, in {:?}", model.spec, speech.languages);
                }
            }
        }
    }
}
