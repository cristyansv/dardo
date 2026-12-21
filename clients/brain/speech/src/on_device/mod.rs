//! Speech models that run on this computer.

mod catalog;
mod cohere;
mod language;
mod mel;
mod noise;
mod parakeet;
mod runtime;
mod store;
mod vocabulary;
mod worker;

use std::path::Path;

use freefall_kernel::config::Env;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Recognizer, SpeechError};
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use ort::session::RunOptions;

use catalog::Family;
pub use catalog::{MODELS, NoSuchModel, SpeechModel, find};
pub use store::{Store, StoreError};
use worker::{Recording, WORKER};

/// Speech-to-text by a model on this computer.
pub struct OnDevice {
    model: &'static SpeechModel,
    store: Store,
    language: &'static str,
}

impl OnDevice {
    /// `language` is a code such as `es`, or empty.
    pub fn new(model: &'static SpeechModel, language: &str, env: &Env) -> OnDevice {
        OnDevice {
            model,
            store: Store::new(env),
            language: language::choose(model, language, env),
        }
    }
}

impl Recognizer for OnDevice {
    fn name(&self) -> &str {
        self.model.spec
    }

    /// Loads the model and runs it once: the first run is several times
    /// slower than the next ones, and no request should pay for it.
    fn warm(&self) -> LocalBoxFuture<'_, Result<(), SpeechError>> {
        let hiss = noise::Noise::new()
            .series(0)
            .take(mel::RATE as usize)
            .map(|x| (30.0 * x) as i16)
            .collect();
        self.transcribe(hiss, mel::RATE)
            .map(|text| text.map(|_| ()))
            .boxed_local()
    }

    fn transcribe(&self, samples: Samples, rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        WORKER
            .transcribe(
                self.model,
                &self.store,
                Recording {
                    samples,
                    rate,
                    language: self.language,
                },
            )
            .boxed_local()
    }
}

/// A loaded model.
trait Engine {
    /// `wave` is mono, from -1 to 1, at `mel::RATE`. `run` can end the work
    /// from another thread.
    fn transcribe(&mut self, wave: &[f32], language: &str, run: &RunOptions) -> ort::Result<String>;
}

type LoadError = Box<dyn std::error::Error>;
type Loaded = Result<Box<dyn Engine>, LoadError>;

fn load(model: &SpeechModel, folder: &Path) -> Loaded {
    Ok(match model.family {
        Family::Cohere => Box::new(cohere::Cohere::load(folder)?),
        Family::Parakeet { graphs } => Box::new(parakeet::Parakeet::load(folder, graphs)?),
    })
}

#[cfg(test)]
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
                ("fr_stop", "fr", "Arrête."),
                ("cough", "en", ""),
            ] {
                let speech = OnDevice::new(model, language, &env);
                let text = speech.transcribe(recorded(clip).into(), mel::RATE).await.unwrap();
                assert_eq!(text, said, "{}, {clip}", model.spec);
            }
        }
    }
}
