//! What every part of the brain shares: the values they pass around (pictures,
//! the clock of a session, the settings), how secrets are taken out of a text,
//! and the traits a part asks for instead of naming a company.
//!
//! A part depends on this crate and on the rules it needs (`freefall-gate`,
//! `freefall-lines`), and never on another part that talks to a service. Only
//! a program (`brain/cli`, `mac/program`) picks those.
//!
//! Everything runs on one thread, so what is shared is `Rc` and `Cell`. What
//! would hold that thread for more than a few milliseconds (speech, pictures)
//! goes to [`job::off_thread`].

pub mod clock;
pub mod config;
pub mod connection;
pub mod decider;
pub mod egress;
pub mod frame;
pub mod job;
pub mod keyless;
pub mod language;
pub mod look;
pub mod model;
pub mod online;
pub mod phrases;
pub mod price;
pub mod private;
pub mod recipient;
pub mod redact;
pub mod ring;
pub mod speech;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod wav;
pub mod wire;

pub use clock::SessionClock;
pub use config::{Config, split_spec};
pub use decider::{Answer, Decider, Observation, Question};
pub use frame::Frame;
pub use freefall_protocol::brain::{Platform, Tokens};
pub use job::Job;
pub use look::Look;
pub use model::{Conversation, Message, Model, ModelError, Role, StreamTiming, Turn};
pub use ring::FrameRing;
pub use speech::{Recognizer, SpeechError};
