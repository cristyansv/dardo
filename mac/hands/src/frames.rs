//! Freefall's own ordinary windows, such as the settings: they are in no picture,
//! so the agent does not know that they are there.

use std::time::Duration;

use freefall_system::ask_on_main;
use objc2_app_kit::{NSApplication, NSNormalWindowLevel, NSTextView, NSWindow};

/// So long the main thread may take. It never waits for anything itself.
const PATIENCE: Duration = Duration::from_secs(1);

/// What of this program gets the keys while it is in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// A field in such a window: the user writes there.
    Field,
    /// Only the window itself, and what is typed is lost.
    Window,
    /// The box of the menu, or a card over the screen.
    Elsewhere,
    /// Nothing. The window was closed, or a panel of another app has them.
    Nothing,
}

pub trait Frames {
    fn focus(&self) -> Focus;
    /// They go behind the windows of all other apps. Whoever wants to know
    /// whether they did looks at the desk.
    fn step_aside(&self);
}

/// Those of this program.
pub struct MacFrames;

impl Frames for MacFrames {
    fn focus(&self) -> Focus {
        let focus = ask_on_main(PATIENCE, |main| {
            Focus::of(NSApplication::sharedApplication(main).keyWindow().as_deref())
        });
        // A program that hangs does nothing with what is typed.
        focus.unwrap_or(Focus::Window)
    }

    /// Not hidden: they stay open and come back as those of any app do, and
    /// what the agent shows over the screen stays there.
    fn step_aside(&self) {
        ask_on_main(PATIENCE, |main| {
            let windows = NSApplication::sharedApplication(main).windows();
            for window in windows
                .iter()
                .filter(|window| window.isVisible() && is_ordinary(window))
            {
                window.orderBack(None);
            }
        });
    }
}

impl Focus {
    /// `key`: the window of this program that has the keys. On the main thread.
    pub fn of(key: Option<&NSWindow>) -> Focus {
        match key {
            None => Focus::Nothing,
            Some(window) if !is_ordinary(window) => Focus::Elsewhere,
            Some(window) if is_written_in(window) => Focus::Field,
            Some(_) => Focus::Window,
        }
    }
}

/// On the layer of the windows of all apps.
fn is_ordinary(window: &NSWindow) -> bool {
    window.level() == NSNormalWindowLevel
}

/// AppKit writes in every field with a text view of the window. A text that can
/// only be selected has one too.
fn is_written_in(window: &NSWindow) -> bool {
    let first = window.firstResponder();
    let text = first.and_then(|first| first.downcast::<NSTextView>().ok());
    text.is_some_and(|text| text.isEditable())
}
