//! Live: an open microphone, a model that hears the user and sees the screen,
//! and the tools it works with.

mod command;
mod desk;
mod ears;
mod errand;
mod eyes;
mod failure;
mod finder;
mod history;
mod live;
mod matching;
mod mind;
mod plan;
mod pointing;
mod prompt;
#[cfg(test)]
mod random_talk;
mod reply;
mod request;
mod sight;
mod targets;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod tools;

pub use desk::{ActingTurn, Delegated, Desk, NOT_UNDERSTOOD, News, Note, Order, Ordered};
pub use ears::RATE;
pub use errand::Errand;
pub use eyes::{Act, Eyes, VISIBLY};
pub use failure::Failure;
pub use finder::Finder;
pub use live::{Live, Parts};
pub use mind::{Answer, QUESTION_MARKS};
pub use plan::Plan;
pub use prompt::{Reaches, for_computer, instructions};
pub use targets::Targets;
pub use tools::{AFTER_A_FAILURE, BUSY, Tools};
