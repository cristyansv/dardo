//! The Mac app without its windows: what the user chose, a session with the
//! brain, and what there is to see.
#![cfg(target_os = "macos")]
#![cfg_attr(not(test), expect(dead_code, reason = "the session that uses them comes next"))]

mod memory;
mod notice;
mod settings;
mod sharing;
mod shortcut;
mod tasks;
mod words;

pub use notice::Notice;
pub use settings::{Settings, Speed};
pub use sharing::Sharing;
pub use shortcut::{Modifier, Shortcut};
pub use tasks::{STAGES, State, Step, Task};
