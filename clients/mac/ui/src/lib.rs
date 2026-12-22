//! The windows of the Mac app: the icon in the menu bar with its box, the
//! settings, the history, the first steps, and the shortcuts that work in
//! every app.
//!
//! What a window shows is a value, a `Page`, that a pure function in `pages`
//! makes. `draw` puts all of them on the screen, and a `shell` holds them.
#![cfg(target_os = "macos")]

mod app;
mod clock;
mod draw;
mod host;
mod hotkeys;
mod keyboard;
mod own;
mod page;
mod pages;
mod place;
mod report;
mod run;
mod shell;
mod shortcuts;
mod shown;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod this_mac;
mod windows;

pub use run::run;
