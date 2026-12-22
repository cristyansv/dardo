//! What every part of the Mac app knows of the Mac: places on its screens,
//! apps, windows and what accessibility says of them. [`Desk`] is what the
//! parts ask for; [`Mac`] is the one behind it, and tests have their own.
#![cfg(target_os = "macos")]

mod ax;
mod desk;
mod element;
mod mac;
mod place;
mod process;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use ax::Node;
pub use desk::{App, Desk, Window};
pub use element::{Attribute, Element, Facts, Handle};
pub use mac::Mac;
pub use place::{Display, Mapping, Point, Rect};
pub use process::Process;
