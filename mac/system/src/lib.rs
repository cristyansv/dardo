//! What every part of the Mac app knows of the Mac: places on its screens,
//! apps, windows and what accessibility says of them. [`Desk`] is what the
//! parts ask for; [`Mac`] is the one behind it, and tests have their own.
#![cfg(target_os = "macos")]

mod ax;
mod desk;
mod element;
mod event;
mod internet;
mod mac;
mod main_thread;
mod own;
mod place;
mod process;
mod reopen;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod under;

pub use ax::Node;
pub use desk::{App, Desk, Window};
pub use element::{Answer, Attribute, Element, Facts, Handle, Unanswered};
pub use event::{EVENT_TAG, address};
pub use internet::Internet;
pub use mac::{Mac, clicks, is_locked};
pub use main_thread::{ask_on_main, spawn_on_main};
pub use own::OwnWindows;
pub use place::{Display, Mapping, Point, Rect};
pub use process::Process;
pub use reopen::Reopen;
