//! Hearing: from microphone samples to words.

mod audio;
mod early;
mod fallback;
mod make;
mod on_device;
mod one_phrase;
mod pause;
mod seam;
mod services;
#[cfg(test)]
mod testing;
mod utterance;
mod vad;
mod wake;

pub use audio::{level, resampled};
pub use early::EarlyTranscriber;
pub use make::{early_enabled, make, push_to_talk};
pub use on_device::{HOW_TO_GET_ONE, MODELS, NoSuchModel, OnDevice, SpeechModel, Store, StoreError, find};
pub use one_phrase::OnePhrase;
pub use pause::{Pause, PauseWatch};
pub use seam::join;
pub use services::{ServerState, WhisperServer};
pub use utterance::{clean_transcript, heard_speech, is_cancel, is_mute, is_stop};
pub use vad::{SHORTEST_SILENCE, Vad, Voice};
pub use wake::wake;
