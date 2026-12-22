//! Live with a service that hears the microphone, sees the screen and speaks:
//! Gemini Live, OpenAI Realtime or Qwen Omni.

mod call;
mod calls;
mod check;
mod link;
mod make;
mod outbox;
mod pace;
mod prompt;
mod realtime;
mod screen;
mod service;
mod socket;
mod talk;
#[cfg(test)]
mod testing;
mod wire;

pub use make::make;
pub use realtime::{Parts, Realtime};
