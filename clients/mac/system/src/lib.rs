//! What every part of the Mac app knows of the Mac: places on its screens,
//! apps, windows and what accessibility says of them. [`Desk`] is what the
//! parts ask for; [`Mac`] is the one behind it, and tests have their own.
#![cfg(target_os = "macos")]

mod ax;
mod desk;
mod element;
mod mac;
mod main_thread;
mod own;
mod place;
mod process;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod under;

pub use ax::Node;
pub use desk::{App, Desk, Window};
pub use element::{Answer, Attribute, Element, Facts, Handle, Unanswered};
pub use mac::Mac;
pub use main_thread::spawn_on_main;
pub use own::{Known, OwnWindows};
pub use place::{Display, Mapping, Point, Rect};
pub use process::Process;

/// On every event Freefall posts (`kCGEventSourceUserData`), so that it does
/// not take them for the user's.
pub const EVENT_TAG: i64 = 0x05C7_D1FE;
