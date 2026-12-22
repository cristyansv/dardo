//! What Freefall hears and says on this Mac: the microphone, the voice of the
//! agent, Apple's speech recognition. And the small services of the system
//! around them: permissions, the keychain, opening at login.
#![cfg(target_os = "macos")]

mod chunks;
mod core_audio;
mod draft;
mod inputs;
mod keychain;
pub mod login_item;
mod microphone;
mod permission;
mod player;
mod reader;
mod recognizer;
mod resample;
mod ring;
mod speaker;
mod watch;

pub use chunks::{RATE, Samples};
pub use draft::Draft;
pub use inputs::{Input, inputs};
pub use keychain::Keychain;
pub use microphone::{Heard, Microphone};
pub use permission::{Access, Permission};
pub use player::Player;
pub use reader::{Reader, Voice, voices};
pub use recognizer::transcribe;
pub use watch::{Alarm, Watch};
