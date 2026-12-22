//! The Mac that the windows are on: what they read of it, and what they do
//! with it. A test plays one.

use std::path::PathBuf;
use std::rc::Rc;

use freefall_app::Shortcut;
use freefall_voice::Input;
use objc2::rc::Retained;
use objc2_app_kit::{NSStatusItem, NSWindow};
use objc2_foundation::NSPoint;
use tokio::sync::oneshot;

use crate::clock::Clock;
use crate::own::Login;
use crate::place::Display;
use crate::shortcuts::Key;

/// What takes a moment to find out. Nothing comes when it cannot be found out.
pub type Soon<T> = oneshot::Receiver<T>;

/// Which of our shortcuts went down, or up.
pub type Told = Rc<dyn Fn(Key, bool)>;

pub trait Host {
    fn clock(&self) -> Clock;
    /// The names of those that are in the Dock.
    fn apps(&self) -> Vec<String>;
    fn microphones(&self) -> Vec<Input>;
    fn login(&self) -> Soon<Login>;
    /// And how it is then.
    fn open_at_login(&self, on: bool) -> Soon<Login>;
    fn copy(&self, text: &str);
    /// Opens a page of the web in their browser.
    fn browse(&self, page: &str);

    /// What macOS changes the language of the keyboard with.
    fn keyboard(&self) -> Vec<Shortcut>;
    /// From now on these are ours in every app, and no others. The answer is
    /// those that another app has.
    fn grab(&self, keys: &[(Key, Shortcut)], told: Told) -> Vec<Shortcut>;

    fn displays(&self) -> Vec<Display>;
    fn pointer(&self) -> NSPoint;
    /// A place in the menu bar.
    fn status_item(&self) -> Option<Retained<NSStatusItem>>;
    /// What the user writes comes to us.
    fn activate(&self);
    /// The user sees it now, and writes in it.
    fn front(&self, window: &NSWindow);
    fn quit(&self);

    /// The programs that change what macOS allows us.
    fn settings(&self) -> Vec<PathBuf>;
    /// Opens us again as soon as this program is gone.
    fn come_back(&self);
}
