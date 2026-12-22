//! Speech-to-text by a server.

mod deepseek;
mod form;
mod gemini;
mod openai;
mod wav;
mod whisper_server;

use std::time::Duration;

use freefall_kernel::SpeechError;

pub use deepseek::DeepSeek;
pub use gemini::Gemini;
pub use openai::OpenAi;
pub use whisper_server::{ServerState, WhisperServer};

use crate::audio::seconds;

/// The key to send. `None`: the server takes none. An error: it needs one and
/// there is none, so nothing is sent.
pub type Key = Result<Option<String>, SpeechError>;

/// How long a service may take. A slow connection needs about as long to send
/// a recording as it lasts.
fn patience(samples: &[i16], rate: u32) -> Duration {
    Duration::from_secs(30) + Duration::from_secs_f64(seconds(samples, rate))
}
