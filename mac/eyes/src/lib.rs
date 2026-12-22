//! What Freefall sees of this Mac: pictures of the screen or of one app, and
//! what accessibility lists in them. A picture leaves only when every password
//! field that is known is black in it; while that is in doubt, none does.
#![cfg(target_os = "macos")]

mod aim;
mod audience;
mod budget;
mod camera;
mod elements;
mod gate;
mod hold;
mod hurried;
mod jpeg;
mod pace;
mod pixels;
mod plan;
mod secrets;
mod seen;
mod stream;
mod watch;
mod watcher;

pub use elements::{Row, Table, bundle_of, focus, search, secure_fields, table, under};
pub use hold::Hold;
pub use pace::Acted;
pub use secrets::{Scope, typing};
pub use seen::{Options, Seen, Shot, Sight};
pub use watch::{Eyes, undo_a_crash, watch};
