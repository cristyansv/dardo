//! The port for speech-to-text.

use std::fmt;
use std::sync::Arc;

use futures_util::future::{LocalBoxFuture, ready};

/// Why a recording was not transcribed.
#[derive(Debug, Clone, PartialEq)]
pub enum SpeechError {
    /// The service needs a key that is not set.
    MissingKey {
        service: String,
        env: String,
    },
    /// The service takes shorter audio than this. Nothing was sent.
    TooLong {
        service: String,
        seconds: f64,
        limit: f64,
    },
    /// Push to talk is off: the planner runs on this computer and no speech
    /// model on it is picked, so the voice goes nowhere.
    Off,
    /// The model on this computer cannot run; the message is for the user.
    Local(String),
    Status(u16),
    TimedOut,
    /// No server answered at the address.
    Unreachable,
    Network,
    Other(String),
}

impl SpeechError {
    /// A few words for a status line.
    pub fn reason(&self) -> String {
        match self {
            SpeechError::MissingKey { env, .. } => format!("no {env}"),
            SpeechError::TooLong { .. } => "the recording is too long".into(),
            SpeechError::Off => "speech is off".into(),
            SpeechError::Local(_) => "on-device speech failed".into(),
            SpeechError::Status(code) => format!("HTTP {code}"),
            SpeechError::TimedOut => "timed out".into(),
            SpeechError::Unreachable => "no server answered".into(),
            SpeechError::Network => "network error".into(),
            SpeechError::Other(_) => "the service failed".into(),
        }
    }
}

impl fmt::Display for SpeechError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SpeechError::MissingKey { service, env } => {
                write!(
                    f,
                    "{service} speech-to-text needs a key: set {env}, or pick a speech model on this computer"
                )
            }
            SpeechError::TooLong {
                service,
                seconds,
                limit,
            } => {
                write!(
                    f,
                    "{service} takes up to {limit:.0} s of speech; this recording is {seconds:.0} s"
                )
            }
            SpeechError::Off => f.write_str(
                "push to talk is off: your model runs on this computer, so your voice is not sent anywhere. Pick a \
                 speech model on this computer in Settings > Voice",
            ),
            SpeechError::Local(message) | SpeechError::Other(message) => f.write_str(message),
            other => write!(f, "speech-to-text failed: {}", other.reason()),
        }
    }
}

impl std::error::Error for SpeechError {}

/// Mono 16-bit samples, shared so handing them to another thread is free.
pub type Samples = Arc<[i16]>;

pub trait Recognizer {
    /// The spec the settings name, such as `cohere:transcribe-2-nano`.
    fn name(&self) -> &str;

    /// Words are about to come and should not wait for the model: load it, or
    /// bring back what the system took of its memory.
    fn warm(&self) -> LocalBoxFuture<'_, Result<(), SpeechError>> {
        Box::pin(ready(Ok(())))
    }

    /// The words in `samples`; empty when there are none.
    fn transcribe(&self, samples: Samples, rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>>;
}
