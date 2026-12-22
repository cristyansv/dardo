//! The Mac this runs on.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::SystemTime;

use freefall_app::Shortcut;
use freefall_system::{Desk, Mac, Reopen};
use freefall_voice::{Input, login_item};
use objc2::MainThreadMarker;
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::{
    NSApplication, NSEvent, NSPasteboard, NSPasteboardTypeString, NSScreen, NSSquareStatusItemLength, NSStatusBar,
    NSStatusItem, NSWindow, NSWorkspace,
};
use objc2_foundation::{NSBundle, NSDate, NSDateFormatter, NSLocale, NSPoint, NSString, NSTimeZone, NSURL, ns_string};
use tokio::sync::oneshot;

use crate::clock::Clock;
use crate::host::{Host, Soon, Told};
use crate::hotkeys::HotKeys;
use crate::keyboard;
use crate::own::Login;
use crate::place::Display;
use crate::shortcuts::Key;

/// Each page of System Settings is a program of its own, and the one with the
/// permissions quits the apps.
pub const SETTINGS: [&str; 2] = [
    "/System/Applications/System Settings.app",
    "/System/Library/ExtensionKit/Extensions",
];

pub struct ThisMac {
    mtm: MainThreadMarker,
    hot_keys: RefCell<Option<HotKeys>>,
}

impl ThisMac {
    pub fn new(mtm: MainThreadMarker) -> ThisMac {
        ThisMac {
            mtm,
            hot_keys: RefCell::default(),
        }
    }

    fn app(&self) -> Retained<NSApplication> {
        NSApplication::sharedApplication(self.mtm)
    }
}

impl Host for ThisMac {
    fn clock(&self) -> Clock {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        // "j" is how they write hours here: with "a" for AM and PM, or not.
        let hours = ns_string!("j");
        let hours = NSDateFormatter::dateFormatFromTemplate_options_locale(hours, 0, Some(&NSLocale::currentLocale()));
        Clock {
            now: now.map_or(0.0, |now| now.as_secs_f64()),
            offset: |then| {
                NSTimeZone::localTimeZone().secondsFromGMTForDate(&NSDate::dateWithTimeIntervalSince1970(then)) as f64
            },
            is_twelve_hours: hours.is_some_and(|hours| hours.to_string().contains('a')),
        }
    }

    fn apps(&self) -> Vec<String> {
        let in_dock = Mac.apps().into_iter().filter(|app| app.in_dock);
        in_dock.map(|app| app.name).collect()
    }

    fn microphones(&self) -> Vec<Input> {
        freefall_voice::inputs()
    }

    fn login(&self) -> Soon<Login> {
        apart(|| login(None))
    }

    fn open_at_login(&self, on: bool) -> Soon<Login> {
        apart(move || login(login_item::set(on).err()))
    }

    fn copy(&self, text: &str) {
        let clipboard = NSPasteboard::generalPasteboard();
        clipboard.clearContents();
        // SAFETY: a name of AppKit's, there for as long as the program runs.
        clipboard.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
    }

    fn browse(&self, page: &str) {
        if let Some(page) = NSURL::URLWithString(&NSString::from_str(page)) {
            NSWorkspace::sharedWorkspace().openURL(&page);
        }
    }

    fn keyboard(&self) -> Vec<Shortcut> {
        keyboard::read()
    }

    fn grab(&self, keys: &[(Key, Shortcut)], told: Told) -> Vec<Shortcut> {
        // The old ones first: they may be among the new ones.
        self.hot_keys.take();
        let (hot_keys, taken) = HotKeys::new(keys, told, self.mtm);
        self.hot_keys.replace(Some(hot_keys));
        taken
    }

    fn displays(&self) -> Vec<Display> {
        let screens = NSScreen::screens(self.mtm);
        screens.iter().map(|screen| Display::of(&screen)).collect()
    }

    fn pointer(&self) -> NSPoint {
        NSEvent::mouseLocation()
    }

    fn status_item(&self) -> Option<Retained<NSStatusItem>> {
        Some(NSStatusBar::systemStatusBar().statusItemWithLength(NSSquareStatusItemLength))
    }

    fn activate(&self) {
        // What replaces it asks the app at the front to let us, and that one
        // knows nothing of us.
        #[allow(deprecated)]
        self.app().activateIgnoringOtherApps(true);
    }

    fn front(&self, window: &NSWindow) {
        self.activate();
        window.makeKeyAndOrderFront(None);
    }

    fn quit(&self) {
        self.app().terminate(None);
    }

    fn settings(&self) -> Vec<PathBuf> {
        SETTINGS.map(PathBuf::from).into()
    }

    fn come_back(&self) {
        let app = NSBundle::mainBundle().bundlePath().to_string();
        // Without an app around it, somebody runs the program by hand.
        if app.ends_with(".app") {
            // They can still open it themselves.
            let _ = Reopen::default().open(Path::new(&app), "", &[]);
        }
    }
}

fn login(trouble: Option<String>) -> Login {
    let state = login_item::state();
    Login { state, trouble }
}

/// On a thread of its own: the windows go on meanwhile.
fn apart<T: Send + 'static>(find_out: impl FnOnce() -> T + Send + 'static) -> Soon<T> {
    let (tell, told) = oneshot::channel();
    thread::spawn(move || {
        // Nobody may want to know any more.
        let _ = tell.send(autoreleasepool(|_| find_out()));
    });
    told
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_takes_a_moment_comes_from_another_thread() {
        let here = thread::current().id();
        let there = apart(move || thread::current().id()).blocking_recv();
        assert!(there.is_ok_and(|there| there != here));
    }
}
