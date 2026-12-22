//! Freefall for Windows.
//!
//! What a session is comes from `freefall-console`, and the brain is part
//! of the program. This crate adds what only Windows has:
//!
//! - its screen, with Windows.Graphics.Capture. The whole of a display (the
//!   default), or in Private mode the top-level windows of one process (its
//!   number and the moment it was made) on black; without a window there is
//!   no picture ([`winlist`], [`frame`], `win::capture`).
//! - its elements, with UI Automation: only of the app's own windows, and
//!   never what a password field holds ([`uia`], `win::ax`).
//! - its hands. In Background mode the patterns of UI Automation for lines
//!   about an element, and window messages for the others: the pointer of the
//!   user never moves ([`background`]). In Drive mode SendInput, marked as the
//!   agent's own and refused while the user holds a modifier ([`keys`]).
//! - its user: low-level hooks for the keyboard and the mouse, so that Esc
//!   twice stops everything ([`hooks`], `win::monitor`).
//!
//! Whatever decides something is plain Rust and tested on any system. The
//! module `win` only calls Windows, and is compiled there.

pub mod background;
pub mod frame;
pub mod hooks;
pub mod keys;
pub mod uia;
pub mod winlist;

#[cfg(windows)]
pub mod win;

use freefall_console::args::Args;
use freefall_console::runner::{Opened, System};
use freefall_protocol::brain::Platform;

pub const WINDOWS: System = System {
    name: concat!("freefall-windows/", env!("CARGO_PKG_VERSION")),
    platform: Platform::Windows,
    how_to_stop: "Windows draws a yellow border around what Freefall looks at. Press Esc twice to stop it. While a \
                  window that runs as administrator has the focus Freefall cannot see that: click another window \
                  first, or close this one.",
    open,
};

#[cfg(windows)]
fn open(args: &Args) -> Result<Opened, String> {
    win::init()?;
    let target = args.private.as_deref().map(win::find_target).transpose()?;
    let monitor = win::monitor::Monitor::start()?;
    Ok(Opened {
        backends: win::backends(target)?,
        target,
        user: Box::new(move || monitor.drain()),
    })
}

#[cfg(not(windows))]
fn open(_: &Args) -> Result<Opened, String> {
    Err("this program sees and uses the screen of Windows only; with --fake it runs here too".into())
}
