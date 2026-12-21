//! Hearing: from microphone samples to words.

mod on_device;

pub use on_device::{MODELS, NoSuchModel, OnDevice, SpeechModel, Store, StoreError, find};
