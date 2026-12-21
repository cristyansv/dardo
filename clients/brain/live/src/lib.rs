//! Live: an open microphone, a model that hears the user and sees the screen,
//! and the tools it works with.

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
#[cfg(test)]
mod testing;
mod tools;

pub use desk::{ActingTurn, Delegated, Desk, News};
pub use ears::RATE;
pub use eyes::Eyes;
pub use finder::Finder;
pub use live::{Live, Parts};
pub use prompt::instructions;
