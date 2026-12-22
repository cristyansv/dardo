//! What runs the models: ONNX Runtime, on the CPU.

mod cohere;
mod mel;
mod noise;
mod parakeet;
mod runtime;
mod surest;
mod vocabulary;
mod worker;

use std::path::Path;

use freefall_kernel::SpeechError;
use freefall_kernel::speech::Samples;
use ort::session::RunOptions;

use super::catalog::{Family, SpeechModel};
use super::store::Store;
use mel::RATE;
use noise::Noise;
use worker::{Recording, WORKER};

/// `languages`: codes of those the user may be speaking.
pub(super) async fn transcribe(
    model: &'static SpeechModel,
    store: &Store,
    samples: Samples,
    rate: u32,
    languages: &[&'static str],
) -> Result<String, SpeechError> {
    let recording = Recording {
        samples,
        rate,
        languages: languages.to_vec(),
    };
    WORKER.transcribe(model, store, recording).await
}

/// Loads the model and runs it once, unless it has just been used: the first
/// run is several times slower than the next ones, and so is one after the
/// system took back its memory. No request should pay for either.
pub(super) async fn warm(
    model: &'static SpeechModel,
    store: &Store,
    languages: &[&'static str],
) -> Result<(), SpeechError> {
    let noise = Noise::new();
    let hiss = noise.series(0).map(|x| (30.0 * x) as i16);
    let hiss = hiss.take(RATE as usize).collect();
    let recording = Recording {
        samples: hiss,
        rate: RATE,
        languages: languages.to_vec(),
    };
    WORKER.warm(model, store, recording).await
}

/// A loaded model.
trait Engine {
    /// `wave` is mono, from -1 to 1, at `RATE`. Without `languages` it finds
    /// out by itself. `run` can end the work from another thread.
    fn transcribe(&mut self, wave: &[f32], languages: &[&str], run: &RunOptions) -> ort::Result<String>;
}

type LoadError = Box<dyn std::error::Error>;
type Loaded = Result<Box<dyn Engine>, LoadError>;

fn load(model: &SpeechModel, folder: &Path) -> Loaded {
    Ok(match model.family {
        Family::Cohere => Box::new(cohere::Cohere::load(folder)?),
        Family::Parakeet { graphs } => Box::new(parakeet::Parakeet::load(folder, graphs)?),
    })
}
