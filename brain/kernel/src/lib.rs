//! The shared kernel of the Rust brain: the values every part passes around
//! (frames, the session clock, settings), secret scrubbing, and the ports,
//! which are the traits a part asks for instead of naming a vendor.
//!
//! A part depends on this crate and on the rules it needs (`freefall-gate`,
//! `freefall-lines`), never on another part's adapters. Only the binary
//! (`brain/cli`) picks adapters and wires them together.
//!
//! Everything runs on one thread (a tokio `LocalSet`), so shared state is
//! `Rc` and `Cell`, not locks. Work that would hold that thread for more
//! than a few milliseconds (speech, image decoding) goes to a blocking task.

pub mod clock;
pub mod config;
pub mod connection;
pub mod decider;
pub mod egress;
pub mod frame;
pub mod job;
pub mod keyless;
pub mod language;
pub mod model;
pub mod private;
pub mod recipient;
pub mod redact;
pub mod ring;
pub mod speech;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod wire;

pub use clock::SessionClock;
pub use config::{Config, split_spec};
pub use decider::{Answer, Decider, Observation, Question};
pub use frame::Frame;
pub use freefall_protocol::brain::Platform;
pub use job::Job;
pub use model::{Conversation, Delta, Message, Model, ModelError, Role, StreamTiming, Turn};
pub use ring::FrameRing;
pub use speech::{Recognizer, SpeechError};
