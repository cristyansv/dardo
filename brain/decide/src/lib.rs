//! Adapters for the `Decider` port.
//!
//! The offline word check answers at once, from the text alone. The others ask
//! a model or a service, and their replies are untrusted input: one that is
//! not a complete, well-formed set of answers is an error, and the safety gate
//! asks the user. A backend that is away, busy or has no key is another error:
//! then the gate uses the offline words.

mod answers;
mod fake;
mod gemini;
mod jev;
mod local;
mod make;
mod nemotron;
mod openai;
mod questions;
mod service;
mod structured;
#[cfg(test)]
mod testing;

pub use make::make;
