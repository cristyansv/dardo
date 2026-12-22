//! A Mac that is not there, and the windows on it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use freefall_app::{Shortcut, View, Wish};
use freefall_ui::testing::host::*;
use freefall_ui::testing::{App, Pane, samples};
use freefall_voice::login_item::State;
use freefall_voice::{Input, Voice};
use objc2::rc::Retained;
use objc2::{DowncastTarget, MainThreadMarker};
use objc2_app_kit::{
    NSControl, NSStatusItem, NSTabViewController, NSWindow, NSWindowDelegate, NSWindowWillCloseNotification,
};
use objc2_foundation::{NSDate, NSNotification, NSPoint, NSRect, NSRunLoop, NSSize};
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
    /// The ones that change the language of its keyboard.
    pub changes: Vec<Shortcut>,
    /// Another app has come to the front.
    pub stepped_back: RefCell<Option<Box<dyn FnOnce()>>>,
    pub has_quit: Cell<bool>,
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
            changes: vec![],
            stepped_back: RefCell::default(),
            has_quit: Cell::new(false),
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

    fn machine(&self) -> Machine {
        Machine::default()
    }

    fn apps(&self) -> Vec<String> {
        samples::own().apps
    }

    fn microphones(&self) -> Vec<Input> {
        samples::own().microphones
    }

    fn voices(&self) -> Soon<Vec<Voice>> {
        soon(samples::own().voices)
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

    fn keyboard(&self) -> Vec<Shortcut> {
        self.changes.clone()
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

    fn activate(&self) {}

    fn front(&self, window: &NSWindow) {
        self.front.borrow_mut().push(window.into());
    }

    fn step_back(&self, then: Box<dyn FnOnce()>) {
        *self.stepped_back.borrow_mut() = Some(then);
    }

    fn quit(&self) {
        self.has_quit.set(true);
    }
}

pub struct Stage {
    pub app: Rc<App>,
    pub mac: Rc<Mac>,
    pub wishes: UnboundedReceiver<Wish>,
}

impl Stage {
    /// The app has said this.
    pub fn new(view: View, mtm: MainThreadMarker) -> Stage {
        Stage::on(Mac::default(), view, mtm)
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

    /// Of the settings, which are at the front.
    pub fn turn_to(&self, pane: Pane) {
        let tabs = self.window().contentViewController().expect("the tabs");
        let tabs: Retained<NSTabViewController> = tabs.downcast().expect("the tabs");
        let place = Pane::ALL.iter().position(|one| *one == pane).expect("all are there");
        tabs.setSelectedTabViewItemIndex(place as isize);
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
