//! The windows over the screen, on the main thread.

mod answer;
mod button;
mod buttons;
mod call;
mod card;
mod catcher;
mod checklist;
mod clock;
mod companion;
mod cover;
mod glass;
mod live;
mod panel;
#[cfg(any(test, feature = "testing"))]
mod pictured;
mod plan;
mod plate;
mod voice_over;
mod watching;
mod windows;

use std::rc::{Rc, Weak};
use std::sync::Arc;

use freefall_system::{Mac, OwnWindows, Rect, spawn_on_main};
use objc2::MainThreadMarker;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

#[cfg(any(test, feature = "testing"))]
pub(crate) use buttons::Buttons;
pub(crate) use card::Card;
#[cfg(any(test, feature = "testing"))]
pub(crate) use checklist::Checklist;
use live::{Ground, Live, on};
pub use panel::{COMPANION, LIST};
use watching::{LookWatch, look};

use crate::drawing::Drawing;
use crate::paint::{self, Canvas};
use crate::scene::Scene;
use crate::shape::Shape;
use crate::theme::Look;
use crate::touch::Touch;

/// Paints what the [`Stage`](crate::Stage) has to show, over the screen. All
/// of it goes when this is dropped.
pub struct Overlay {
    live: Rc<Live>,
    _look: LookWatch,
}

impl Overlay {
    /// `touches` hears what the user does there, and it is for
    /// [`Stage::touched`](crate::Stage::touched) first of all. `is_posting`:
    /// whether Freefall itself presses something now, which is never an
    /// answer of the user.
    pub fn new(
        main: MainThreadMarker,
        scenes: watch::Receiver<Scene>,
        own: OwnWindows,
        touches: UnboundedSender<Touch>,
        is_posting: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Overlay {
        let ground = Ground {
            desk: Arc::new(Mac),
            look,
            is_unseen: false,
        };
        warm(main);
        let live = Live::new(main, ground, scenes.clone(), own, touches, is_posting);
        let overlay = Overlay::of(main, live);
        overlay.live.turn();
        spawn_on_main(main, follow(Rc::downgrade(&overlay.live), scenes));
        overlay
    }

    fn of(main: MainThreadMarker, live: Rc<Live>) -> Overlay {
        let again = on(&Rc::downgrade(&live), Live::look_again);
        Overlay {
            _look: LookWatch::new(main, again),
            live,
        }
    }
}

/// The system takes a while over the first of everything: letters, signs, and a
/// text that scrolls. Nobody should wait for those, so they are made now, and
/// not shown.
pub(crate) fn warm(main: MainThreadMarker) {
    let canvas = Canvas {
        look: Look::default(),
        scale: 2.0,
        still_at: None,
    };
    paint::warm(canvas);
    let answer = Drawing::plain(Shape::Answer(None), "One **line** of `code`");
    let display = Rect::new(0.0, 0.0, 1000.0, 1000.0);
    Card::new(main, canvas, 0, &answer, display, Rc::new(|_| {}));
}

/// Paints each new scene.
async fn follow(live: Weak<Live>, mut scenes: watch::Receiver<Scene>) {
    while scenes.changed().await.is_ok() {
        let Some(live) = live.upgrade() else { return };
        live.stir();
    }
}

/// For tests: a frame comes only when they ask for it.
#[cfg(feature = "testing")]
impl Overlay {
    /// Its windows are never shown.
    pub fn unseen(
        main: MainThreadMarker,
        desk: Arc<dyn freefall_system::Desk>,
        scenes: watch::Receiver<Scene>,
        own: OwnWindows,
        touches: UnboundedSender<Touch>,
        is_posting: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Overlay {
        let ground = Ground {
            desk,
            look: |_| Look::default(),
            is_unseen: true,
        };
        Overlay::of(main, Live::new(main, ground, scenes, own, touches, is_posting))
    }

    /// Returns when the next one is due.
    pub fn frame(&self, now: std::time::Instant) -> Option<std::time::Instant> {
        self.live.paint(now)
    }

    /// The pointer moved, or Freefall itself moved it.
    pub fn moved(&self, is_posted: bool) {
        self.live.is_posted.set(is_posted);
    }

    /// The displays are others, or the user wants another look.
    pub fn looks_different(&self) {
        self.live.is_stale.set(true);
    }
}
