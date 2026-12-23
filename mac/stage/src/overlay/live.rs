//! When the windows are painted, and what is pressed on them.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_system::{Desk, OwnWindows, spawn_on_main};
use objc2::MainThreadMarker;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSEvent, NSView};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

use super::catcher::{Click, open_menu};
use super::clock::Clock;
use super::watching::PointerWatch;
use super::windows::{Hears, Windows};
use crate::geometry::place_of;
use crate::life::earliest;
use crate::paint::{Button, at_once};
use crate::press::{Press, Target, menu};
use crate::scene::Scene;
use crate::theme::Look;
use crate::touch::Touch;

/// A display that sleeps has no frames, and a question can still be heard.
const LATE: Duration = Duration::from_millis(100);

/// What the windows are over.
pub(super) struct Ground {
    pub desk: Arc<dyn Desk>,
    pub look: fn(MainThreadMarker) -> Look,
    /// For a test: they are made, and never shown.
    pub is_unseen: bool,
}

pub(super) struct Live {
    /// For whoever calls it later.
    me: Weak<Live>,
    marker: MainThreadMarker,
    ground: Ground,
    scenes: watch::Receiver<Scene>,
    touch: Rc<dyn Fn(Touch)>,
    is_posting: Arc<dyn Fn() -> bool + Send + Sync>,
    windows: RefCell<Windows>,
    clock: Clock,
    last_turn: Cell<Instant>,
    /// Only while it matters where the pointer goes.
    pointer: RefCell<Option<PointerWatch>>,
    /// Freefall itself moved the pointer the last time.
    pub is_posted: Cell<bool>,
    /// The windows may be for a Mac that looked different.
    pub is_stale: Cell<bool>,
    /// What the user pressed and has not let go yet.
    press: RefCell<Option<Press>>,
    is_in_menu: Cell<bool>,
}

/// For a call that can come when all of it is gone.
pub(super) fn on(live: &Weak<Live>, does: impl Fn(&Live) + 'static) -> impl Fn() + 'static {
    let live = live.clone();
    move || {
        if let Some(live) = live.upgrade() {
            does(&live);
        }
    }
}

impl Live {
    pub fn new(
        marker: MainThreadMarker,
        ground: Ground,
        scenes: watch::Receiver<Scene>,
        own: OwnWindows,
        touches: UnboundedSender<Touch>,
        is_posting: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Rc<Live> {
        Rc::new_cyclic(|me: &Weak<Live>| {
            // Nobody hears it any more when the app ends.
            let touch: Rc<dyn Fn(Touch)> = Rc::new(move |did| drop(touches.send(did)));
            let (pressed, clicked) = (me.clone(), me.clone());
            let hears = Hears {
                touch: touch.clone(),
                press: Rc::new(move |button| pressed.upgrade().is_some_and(|live| live.press(button))),
                click: Rc::new(move |click, event, view| {
                    if let Some(live) = clicked.upgrade() {
                        live.click(click, event, view);
                    }
                }),
            };
            Live {
                me: me.clone(),
                marker,
                windows: RefCell::new(Windows::new(marker, own, ground.is_unseen, hears)),
                ground,
                scenes,
                touch,
                is_posting,
                clock: Clock::new(marker, on(me, Live::turn)),
                last_turn: Cell::new(Instant::now()),
                pointer: RefCell::default(),
                is_posted: Cell::new(false),
                is_stale: Cell::new(true),
                press: RefCell::default(),
                is_in_menu: Cell::new(false),
            }
        })
    }

    /// The Mac looks different. It may say so while a window is being made, so
    /// this waits until that is over.
    pub fn look_again(&self) {
        self.is_stale.set(true);
        let live = self.me.clone();
        spawn_on_main(self.marker, async move {
            if let Some(live) = live.upgrade() {
                live.turn();
            }
        });
    }

    /// The next frame shows what is new. When none comes, this is one.
    pub fn stir(&self) {
        if !self.clock.runs() || self.last_turn.get().elapsed() > LATE {
            self.turn();
        }
    }

    /// One frame, after which it is known when the next one comes.
    pub fn turn(&self) {
        // Only events of AppKit empty its pool, and none may come for hours.
        autoreleasepool(|_| {
            let now = Instant::now();
            self.last_turn.set(now);
            match self.paint(now) {
                Some(next) if next <= now => self.run(),
                Some(next) => self.clock.wait(next, now),
                None => self.clock.stop(),
            }
        });
    }

    /// A frame with each of the display, until one says that it is enough.
    fn run(&self) {
        if let Some(display) = self.windows.borrow().display() {
            self.clock.run(display.id);
        }
    }

    /// Returns when it looks different the next time by itself.
    pub fn paint(&self, now: Instant) -> Option<Instant> {
        if self.is_stale.get() {
            let displays = self.ground.desk.displays();
            // A Mac that sleeps has none. The next time it may have one.
            self.is_stale.set(displays.is_empty());
            self.clock.renew();
            self.windows
                .borrow_mut()
                .renew((self.ground.look)(self.marker), displays);
        }
        let pointer = self.ground.desk.pointer();
        let scene = self.scenes.borrow().clone();
        let mut windows = self.windows.borrow_mut();
        let next = at_once(|| {
            let next = windows.show(&scene, pointer, now);
            // An open menu keeps what it is about.
            if self.is_in_menu.get() {
                return next;
            }
            let of_user = Some(pointer).filter(|_| !self.is_posted.get());
            earliest([next, windows.hover(&scene, of_user, now)])
        });
        self.watch_pointer(windows.follows_pointer(&scene, now));
        next
    }

    fn watch_pointer(&self, matters: bool) {
        let mut watch = self.pointer.borrow_mut();
        if watch.is_some() == matters {
            return;
        }
        let live = self.me.clone();
        let moved = move |is_posted| {
            if let Some(live) = live.upgrade() {
                live.moved(is_posted);
            }
        };
        self.is_posted.set(false);
        *watch = matters.then(|| PointerWatch::new(moved));
    }

    /// The pointer did, or Freefall itself moved it.
    fn moved(&self, is_posted: bool) {
        self.is_posted.set(is_posted);
        if self.is_stale.get() {
            // There was no display. Who moves the pointer has woken it up.
            self.turn();
        } else {
            self.run();
        }
    }

    fn click(&self, click: Click, event: &NSEvent, view: &NSView) {
        let Some(window) = view.window() else { return };
        let place = window.convertPointToScreen(event.locationInWindow());
        let now = Instant::now();
        let on = {
            let windows = self.windows.borrow();
            windows.at(place_of(place, windows.main()), now)
        };
        let on = on.map(|(on, _)| on);
        let scene = self.scenes.borrow().clone();
        let posting = (self.is_posting)();
        let pressed = self.press.take();
        match (click, on) {
            (Click::Down, Some(on)) => *self.press.borrow_mut() = Press::new(on, &scene, posting, now),
            (Click::Up, on) => {
                let does = pressed.and_then(|press| press.end(on, &scene, posting, now));
                does.into_iter().for_each(|touch| (self.touch)(touch));
            }
            (Click::ForMenu, Some(Target::Drawing(number))) => {
                let Some(mark) = scene.marks.iter().find(|mark| mark.number == number) else {
                    return;
                };
                self.is_in_menu.set(true);
                open_menu(self.marker, menu(mark), &self.touch, event, view);
                self.is_in_menu.set(false);
                self.run();
            }
            _ => {}
        }
    }

    /// With VoiceOver. `false`: that does not count now.
    fn press(&self, button: Button) -> bool {
        let (on, now) = (Target::Pill(Some(button)), Instant::now());
        let scene = self.scenes.borrow().clone();
        let posting = (self.is_posting)();
        let press = Press::new(on, &scene, posting, now);
        let does = press.and_then(|press| press.end(Some(on), &scene, posting, now));
        does.map(|touch| (self.touch)(touch)).is_some()
    }
}
