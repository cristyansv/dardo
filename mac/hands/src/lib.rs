//! Runs the agent's lines on this Mac: mouse, keys, accessibility, opening
//! things, the clipboard. The user's own hands come first: they stop it
//! between two events.
#![cfg(target_os = "macos")]

mod aim;
mod brake;
mod bundle;
mod chords;
mod echo;
mod field;
mod find;
mod frames;
pub mod keys;
mod layout;
mod open_now;
mod order;
mod pace;
mod pages;
mod places;
mod plan;
mod poster;
mod question;
mod runner;
mod sections;
mod shortcuts;
mod tabs;
mod takeover;
mod tap;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod twice;
mod unread;
mod view;
mod worker;
mod workspace;

pub use brake::Brake;
pub use find::unchanged;
pub use frames::{Focus, Frames, MacFrames};
pub use layout::{Following, Layout};
pub use open_now::names_open_now;
pub use order::{Action, Done, Order, Refusal, Scope, Target, Use};
pub use places::{Place, installed_apps};
pub use plan::{Event, Input, To};
pub use poster::{Poster, Quartz};
pub use runner::Runner;
pub use takeover::Tolerance;
pub use tap::{Takeover, Tap};
pub use twice::Twice;
pub use unread::Sent;
pub use worker::{Hands, Work};
pub use workspace::{MacWorkspace, Opened, Opening, Workspace};
