//! Freefall for Linux.
//!
//! What a session is comes from `freefall-console`, and the brain is part
//! of the program. This crate adds what only Linux has, on X11 (`x11`) and on
//! Wayland (the xdg-desktop-portal: [`portal`], `portal_dbus`, `pw`):
//!
//! - its screen. The whole of a display (the default): the root window, or a
//!   monitor the user shares in the dialog of the desktop, which PipeWire
//!   delivers ([`pixels`]). In Private mode the windows of one process (its
//!   number and the moment it was made): their own pixmaps on black, and only
//!   once the app has drawn into them ([`windows`]), or the one window the
//!   user picks in the dialog.
//! - its elements, with AT-SPI: only of the app's own connections to the bus,
//!   checked again for every name met on the way, and never what a password
//!   field holds ([`atspi`], [`ax`]). A session of the whole screen does not
//!   touch AT-SPI at all.
//! - its hands. In Background mode the actions of AT-SPI, and nothing else:
//!   the pointer of the user never moves. In Drive mode XTest, or the
//!   RemoteDesktop portal ([`input`], [`keysyms`]).
//! - its user: Esc twice from the raw events of XInput2, or the shortcut the
//!   user confirms for the GlobalShortcuts portal ([`monitor`]). A mode that
//!   acts does not start without one of them.
//!
//! Whatever decides something is plain Rust and tested on any system. What
//! only calls Linux (`desktop` and what it uses) is compiled there.

pub mod atspi;
pub mod ax;
pub mod display;
pub mod input;
pub mod keysyms;
pub mod monitor;
pub mod pixels;
pub mod portal;
pub mod proc;
pub mod target;
pub mod windows;

#[cfg(target_os = "linux")]
pub mod atspi_dbus;
#[cfg(target_os = "linux")]
pub mod desktop;
#[cfg(target_os = "linux")]
pub mod portal_dbus;
#[cfg(all(target_os = "linux", feature = "pipewire"))]
pub mod pw;
#[cfg(target_os = "linux")]
pub mod x11;

#[cfg(target_os = "linux")]
use desktop::open;
use freefall_console::runner::System;
use freefall_protocol::brain::Platform;

pub const LINUX: System = System {
    name: concat!("freefall-linux/", env!("CARGO_PKG_VERSION")),
    platform: Platform::Linux,
    how_to_stop: "Press Esc twice to stop it. On Wayland no program sees your keys: use the shortcut your desktop \
                  asks you to confirm when it starts.",
    open,
};

#[cfg(not(target_os = "linux"))]
fn open(_: &freefall_console::args::Args) -> Result<freefall_console::runner::Opened, String> {
    Err("this program sees and uses the screen of Linux only; with --fake it runs here too".into())
}
