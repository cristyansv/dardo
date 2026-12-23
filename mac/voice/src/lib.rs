//! What Freefall hears and says on this Mac: the microphone, and who else uses
//! one, the voice of the agent, Apple's speech recognition. And the small
//! services of the system around them: permissions, opening at login.
#![cfg(target_os = "macos")]

mod chunks;
mod core_audio;
mod inputs;
mod lid;
mod link;
pub mod login_item;
mod microphone;
mod others;
mod permission;
mod player;
mod reader;
mod recognizer;
mod resample;
mod ring;
mod speaker;
mod watch;
mod whom;

pub use chunks::Samples;
pub use inputs::{Input, inputs};
pub use microphone::{Heard, Microphone};
pub use others::Others;
pub use permission::{Access, Permission};
pub use player::Player;
pub use reader::{Reader, Voice, voices};
pub use recognizer::transcribe;
pub use watch::{Alarm, Watch};
