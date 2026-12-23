//! Adapters for the `Decider` port.
//!
//! They ask a model or a service, and the replies are untrusted input: one that
//! is not a complete, well-formed set of answers is an error, and the safety
//! gate asks the user. A backend that is away, busy or has no key is another
//! error: then the gate goes by the words alone, as it does without a decider.

mod answers;
mod fake;
mod gemini;
mod jev;
mod make;
mod nemotron;
mod openai;
mod questions;
mod service;
mod structured;
#[cfg(test)]
mod testing;

pub use make::make;
