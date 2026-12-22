//! Looks at the screen on a thread of its own, for as long as somebody wants
//! to see it.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::Instant;

use freefall_system::{Desk, Mac, OwnWindows};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::aim::Aim;
use crate::audience::Audience;
use crate::camera::Refused;
use crate::hurried;
use crate::pace::{Acted, Pace};
use crate::secrets::{self, Accessibility};
use crate::seen::{Options, Seen, Sight};
use crate::stream::{Buffer, Stream};
use crate::watcher::{Event, Watcher};

/// Looks until it is dropped.
pub struct Eyes {
    is_gone: Arc<AtomicBool>,
    events: Sender<Event<Buffer>>,
    thread: Option<JoinHandle<()>>,
}

/// What goes wrong comes as [`Seen::Lost`].
pub fn watch(
    sight: Sight,
    options: Options,
    desk: Arc<dyn Desk>,
    own: OwnWindows,
    acted: Acted,
) -> (Eyes, UnboundedReceiver<Seen>) {
    let (told, seen) = unbounded_channel();
    let (events, coming) = channel();
    let is_gone = Arc::new(AtomicBool::new(false));
    let audience = Audience {
        seen: told,
        is_gone: is_gone.clone(),
    };
    let watching = audience.clone();
    let (from_stream, from_looker) = (events.clone(), events.clone());
    let look = move || {
        let found = move |found| {
            let _ = from_looker.send(Event::Found(found, Instant::now()));
        };
        let looker = Accessibility::new(desk.clone(), options.note, found);
        let aim = Aim::new(sight, options.longest, desk.clone(), own, Stream::new(from_stream));
        let pace = Pace::new(options.pace, acted);
        Watcher::new(aim, pace, looker, desk, watching, options.quality, Instant::now()).run(&coming);
    };
    let thread = hurried::spawn("eyes", look).ok();
    if thread.is_none() {
        audience.end(Refused::Failed.into());
    }
    let eyes = Eyes {
        is_gone,
        events,
        thread,
    };
    (eyes, seen)
}

impl Eyes {
    /// Waits until the screen is not recorded any more and the other apps are
    /// as they were. For when the program ends; otherwise it is enough to
    /// drop it.
    pub fn close(mut self) {
        self.leave();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    fn leave(&self) {
        self.is_gone.store(true, Ordering::Release);
        let _ = self.events.send(Event::Closed);
    }
}

impl Drop for Eyes {
    fn drop(&mut self) {
        self.leave();
    }
}

/// Switches off in other apps what a run that crashed left switched on. For
/// when the program starts, with the file of [`Options::note`].
pub fn undo_a_crash(note: &Path) {
    secrets::undo_a_crash(note, &Mac);
}
