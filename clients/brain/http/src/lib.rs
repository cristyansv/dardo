//! One HTTP client for every service the brain calls.
//!
//! No vendor SDKs: a request is a URL, headers and JSON. Errors name the host
//! and what went wrong, with credentials scrubbed, so they can be shown.

mod client;
mod error;
mod events;
#[cfg(feature = "testing")]
pub mod testing;

pub use client::{Http, Request, json_body};
pub use error::{HttpError, Problem, error_text};
pub use events::EventParser;
