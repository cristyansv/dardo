//! Speech models that run on this computer.

mod catalog;
#[cfg(feature = "engine")]
mod engine;
#[cfg(not(feature = "engine"))]
#[path = "no_engine.rs"]
mod engine;
mod language;
mod spelling;
mod store;

use freefall_kernel::config::Words;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Config, Recognizer, SpeechError};
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;

pub use catalog::{HOW_TO_GET_ONE, MODELS, NoSuchModel, SpeechModel, find};
use spelling::as_the_user_writes;
pub use store::{Store, StoreError};

/// Speech-to-text by a model on this computer.
pub struct OnDevice {
    model: &'static SpeechModel,
    store: Store,
    languages: Vec<&'static str>,
    words: Words,
    apps: Words,
}

/// What is known of the user before they talk.
#[derive(Clone, Default)]
#[cfg_attr(not(feature = "engine"), expect(dead_code, reason = "nothing hears them"))]
struct Hints {
    /// Codes of the languages they may be speaking. Empty: the model has to
    /// find out.
    languages: Vec<&'static str>,
    /// Their own words, as they write them.
    words: Vec<String>,
    /// The names of the apps on this computer.
    apps: Vec<String>,
}

impl OnDevice {
    pub fn new(model: &'static SpeechModel, config: &Config) -> OnDevice {
        OnDevice {
            model,
            store: Store::new(&config.env),
            languages: language::choose(model, &config.stt_language, &config.env),
            words: config.words.clone(),
            apps: config.apps.clone(),
        }
    }

    fn hints(&self) -> Hints {
        Hints {
            languages: self.languages.clone(),
            words: self.words.list(),
            apps: self.apps.list(),
        }
    }
}

impl Recognizer for OnDevice {
    fn name(&self) -> &str {
        self.model.spec
    }

    fn warm(&self) -> LocalBoxFuture<'_, Result<(), SpeechError>> {
        engine::warm(self.model, &self.store, self.hints()).boxed_local()
    }

    fn transcribe(&self, samples: Samples, rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        let hints = self.hints();
        async move {
            let words = hints.words.clone();
            let text = engine::transcribe(self.model, &self.store, samples, rate, hints).await?;
            Ok(as_the_user_writes(&text, &words))
        }
        .boxed_local()
    }
}

#[cfg(all(test, feature = "engine"))]
mod tests {
    use freefall_kernel::config::Env;

    use super::*;
    use crate::testing::recorded;

    /// `cargo test -p freefall-speech -- --ignored`
    #[tokio::test]
    #[ignore = "needs a downloaded speech model"]
    async fn the_downloaded_models_understand_recorded_speech() {
        let config = Config {
            env: Env::from_process(),
            ..Config::default()
        };
        let store = Store::new(&config.env);
        let models: Vec<_> = MODELS.iter().filter(|model| store.has(model)).collect();
        assert!(!models.is_empty(), "there is none in {store:?}");
        for model in models {
            for (clip, language, said) in [
                ("en_open_type", "en", "Open the notes fixture and type hello."),
                ("fr_open_type", "fr", "Ouvre les notes et tape bonjour."),
                ("cough", "en", ""),
            ] {
                for languages in [vec![language], vec!["fr", "en"]] {
                    let mut speech = OnDevice::new(model, &config);
                    speech.languages = languages.clone();
                    let text = speech.transcribe(recorded(clip).into(), 16_000).await.unwrap();
                    assert_eq!(text, said, "{}, {clip}, in {languages:?}", model.spec);
                }
            }
        }
    }
}
