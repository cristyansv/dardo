//! A Mac that is not there, and the windows on it.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use freefall_app::{Shortcut, View, Wish};
use freefall_ui::testing::host::*;
use freefall_ui::testing::{App, samples};
use freefall_voice::Input;
use freefall_voice::login_item::State;
use objc2::rc::Retained;
use objc2::{DowncastTarget, MainThreadMarker};
use objc2_app_kit::{
    NSControl, NSPopUpButton, NSStatusItem, NSWindow, NSWindowDelegate, NSWindowWillCloseNotification,
};
use objc2_foundation::{NSDate, NSNotification, NSPoint, NSRect, NSRunLoop, NSSize, NSString};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::oneshot;

use super::look;

/// It notes what the windows want of it.
pub struct Mac {
    pub display: Display,
    /// The windows that came to the front, the last one last.
    pub front: RefCell<Vec<Retained<NSWindow>>>,
    /// The shortcuts that are ours, and whom to tell of them.
    pub ours: RefCell<Vec<(Key, Shortcut)>>,
    pub told: RefCell<Option<Told>>,
    /// The ones that another app has.
    pub taken: Vec<Shortcut>,
    /// It begins to dictate with Control twice.
    pub dictates: bool,
    /// Those of the web that opened.
    pub pages: RefCell<Vec<String>>,
    /// The programs of its System Settings.
    pub settings: Vec<PathBuf>,
    pub has_quit: Cell<bool>,
    pub comes_back: Cell<bool>,
}

impl Default for Mac {
    /// With a display of 1920 x 1080 and a Dock.
    fn default() -> Mac {
        Mac {
            display: Display {
                frame: rect(0.0, 0.0, 1920.0, 1080.0),
                visible: rect(0.0, 70.0, 1920.0, 985.0),
                notch: None,
            },
            front: RefCell::default(),
            ours: RefCell::default(),
            told: RefCell::default(),
            taken: vec![],
            dictates: false,
            pages: RefCell::default(),
            settings: vec![],
            has_quit: Cell::new(false),
            comes_back: Cell::new(false),
        }
    }
}

pub fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn soon<T>(found: T) -> Soon<T> {
    let (tell, told) = oneshot::channel();
    let _ = tell.send(found);
    told
}

impl Host for Mac {
    fn clock(&self) -> Clock {
        samples::own().clock
    }

    fn microphones(&self) -> Vec<Input> {
        samples::own().microphones
    }

    fn login(&self) -> Soon<Login> {
        soon(Login {
            state: State::On,
            trouble: None,
        })
    }

    fn open_at_login(&self, on: bool) -> Soon<Login> {
        soon(Login {
            state: if on { State::NeedsApproval } else { State::Off },
            trouble: None,
        })
    }

    fn copy(&self, _: &str) {}

    fn browse(&self, page: &str) {
        self.pages.borrow_mut().push(page.into());
    }

    fn dictates(&self) -> bool {
        self.dictates
    }

    fn grab(&self, keys: &[(Key, Shortcut)], told: Told) -> Vec<Shortcut> {
        *self.ours.borrow_mut() = keys.to_vec();
        *self.told.borrow_mut() = Some(told);
        self.taken.clone()
    }

    fn displays(&self) -> Vec<Display> {
        vec![self.display]
    }

    fn pointer(&self) -> NSPoint {
        NSPoint::ZERO
    }

    fn status_item(&self) -> Option<Retained<NSStatusItem>> {
        None
    }

    fn front(&self, window: &NSWindow) {
        self.front.borrow_mut().push(window.into());
    }

    fn quit(&self) {
        self.has_quit.set(true);
    }

    fn settings(&self) -> Vec<PathBuf> {
        self.settings.clone()
    }

    fn come_back(&self) {
        self.comes_back.set(true);
    }
}

pub struct Stage {
    pub app: Rc<App>,
    pub mac: Rc<Mac>,
    pub wishes: UnboundedReceiver<Wish>,
}

impl Stage {
    /// The app has said this, and knows which keys talk.
    pub fn new(view: View, mtm: MainThreadMarker) -> Stage {
        let mut stage = Stage::on(Mac::default(), view, mtm);
        let first = stage.wishes.try_recv();
        assert!(matches!(first, Ok(Wish::TalkKeys(Ok(_)))));
        stage
    }

    pub fn on(mac: Mac, view: View, mtm: MainThreadMarker) -> Stage {
        let mac = Rc::new(mac);
        let (sender, wishes) = unbounded_channel();
        let app = App::new(mac.clone(), sender, mtm);
        app.hear(view);
        Stage { app, mac, wishes }
    }

    /// What has gone to the app since the last time.
    pub fn wishes(&mut self) -> Vec<Wish> {
        std::iter::from_fn(|| self.wishes.try_recv().ok()).collect()
    }

    /// A shortcut that works in every app goes down.
    pub fn hot_key(&self, key: Key) {
        let told = self.mac.told.borrow().clone().expect("somebody wants to know");
        told(key, true);
    }

    pub fn window(&self) -> Retained<NSWindow> {
        self.mac.front.borrow().last().expect("one came to the front").clone()
    }

    pub fn has(&self, name: &str) -> bool {
        look::has(&self.window().contentView().expect("a window has one"), name)
    }

    pub fn named<T: DowncastTarget>(&self, name: &str) -> Retained<T> {
        look::named(&self.window().contentView().expect("a window has one"), name)
    }

    pub fn press(&self, name: &str) {
        // SAFETY: nobody else is told.
        unsafe { self.named::<NSControl>(name).performClick(None) };
    }

    pub fn choose(&self, name: &str, option: &str) {
        let menu = self.named::<NSPopUpButton>(name);
        menu.selectItemWithTitle(&NSString::from_str(option));
        // SAFETY: as a click does it.
        unsafe { menu.sendAction_to(menu.action(), menu.target().as_deref()) };
    }

    /// The user closes the window at the front. AppKit says so only of one
    /// that was on the screen.
    pub fn close(&self) {
        let window = self.window();
        // SAFETY: the notification as AppKit sends it.
        let news = unsafe { NSNotification::notificationWithName_object(NSWindowWillCloseNotification, Some(&window)) };
        window
            .delegate()
            .expect("somebody looks after it")
            .windowWillClose(&news);
    }

    /// The main thread has nothing else to do for so long.
    pub fn wait(&self, seconds: f64) {
        NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(seconds));
    }
}
