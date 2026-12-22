//! Live: an open microphone, a model that hears the user and sees the screen,
//! and the tools it works with.

mod command;
mod desk;
mod ears;
mod eyes;
mod finder;
mod history;
mod live;
mod matching;
mod mind;
mod pointing;
mod prompt;
mod reply;
mod request;
mod targets;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod tools;

pub use desk::{ActingTurn, Delegated, Desk, News};
pub use ears::RATE;
pub use eyes::{Eyes, VISIBLY};
pub use finder::Finder;
pub use live::{Live, Parts};
pub use prompt::{for_computer, instructions};
pub use targets::Targets;
pub use tools::{AFTER_A_FAILURE, Call, MAX_LINES, Op, Tools};
