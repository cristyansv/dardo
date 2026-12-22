//! The Mac this runs on.

use std::cell::RefCell;
use std::ffi::CStr;
use std::ptr;
use std::rc::Rc;
use std::thread;
use std::time::SystemTime;

use block2::RcBlock;
use freefall_app::Shortcut;
use freefall_system::{Desk, Mac, spawn_on_main};
use freefall_voice::{Input, Voice, login_item};
use objc2::MainThreadMarker;
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::{
    NSApplication, NSEvent, NSPasteboard, NSPasteboardTypeString, NSScreen, NSSquareStatusItemLength, NSStatusBar,
    NSStatusItem, NSWindow, NSWorkspace, NSWorkspaceDidActivateApplicationNotification,
};
use objc2_foundation::{
    NSDate, NSDateFormatter, NSHomeDirectory, NSLocale, NSPoint, NSProcessInfo, NSString, NSTimeZone, NSTimer,
    ns_string,
};
use tokio::sync::{Notify, oneshot};

use crate::clock::Clock;
use crate::host::{Host, Soon, Told};
use crate::hotkeys::HotKeys;
use crate::keyboard;
use crate::own::Login;
use crate::place::Display;
use crate::report::Machine;
use crate::shortcuts::Key;

/// How long another app may take to come to the front.
const STEP: f64 = 0.5;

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

    fn machine(&self) -> Machine {
        Machine {
            system: NSProcessInfo::processInfo().operatingSystemVersionString().to_string(),
            model: model(),
            home: NSHomeDirectory().to_string(),
        }
    }

    fn apps(&self) -> Vec<String> {
        let in_dock = Mac.apps().into_iter().filter(|app| app.in_dock);
        in_dock.map(|app| app.name).collect()
    }

    fn microphones(&self) -> Vec<Input> {
        freefall_voice::inputs()
    }

    fn voices(&self) -> Soon<Vec<Voice>> {
        apart(freefall_voice::voices)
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

    fn step_back(&self, then: Box<dyn FnOnce()>) {
        let is_time = Rc::new(Notify::new());
        let (elsewhere, late) = (is_time.clone(), is_time.clone());
        let news = NSWorkspace::sharedWorkspace().notificationCenter();
        let elsewhere = RcBlock::new(move |_| elsewhere.notify_one());
        let late = RcBlock::new(move |_| late.notify_one());
        // SAFETY: both blocks run on this thread, the main one, where a
        // workspace posts and a timer fires.
        let (observer, timer) = unsafe {
            let name = NSWorkspaceDidActivateApplicationNotification;
            let observer = news.addObserverForName_object_queue_usingBlock(Some(name), None, None, &elsewhere);
            let timer = NSTimer::scheduledTimerWithTimeInterval_repeats_block(STEP, false, &late);
            (observer, timer)
        };
        self.app().deactivate();
        spawn_on_main(self.mtm, async move {
            is_time.notified().await;
            // SAFETY: the one that was added there.
            unsafe { news.removeObserver(observer.as_ref()) };
            timer.invalidate();
            then();
        });
    }

    fn quit(&self) {
        self.app().terminate(None);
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

/// Such as "Mac15,3".
fn model() -> String {
    let mut model = [0_u8; 64];
    let mut size = model.len();
    // SAFETY: there is room for as much as it is told.
    unsafe {
        libc::sysctlbyname(
            c"hw.model".as_ptr(),
            model.as_mut_ptr().cast(),
            &raw mut size,
            ptr::null_mut(),
            0,
        )
    };
    CStr::from_bytes_until_nul(&model).map_or(String::new(), |model| model.to_string_lossy().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_says_which_mac_it_was() {
        let model = model();
        assert!(!model.is_empty() && !model.contains('\0'), "{model:?}");
    }

    #[test]
    fn what_takes_a_moment_comes_from_another_thread() {
        let here = thread::current().id();
        let there = apart(move || thread::current().id()).blocking_recv();
        assert!(there.is_ok_and(|there| there != here));
    }
}
