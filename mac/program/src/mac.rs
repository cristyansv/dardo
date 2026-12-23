//! This Mac, for the app.

use std::cell::RefCell;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use freefall_app::{Guard, Running};
use freefall_eyes::{Eyes, Options, Seen, Sight};
use freefall_hands::{
    Hands, Layout, MacFrames, MacWorkspace, Quartz, Runner, Takeover, Tap, Tolerance, names_open_now,
};
use freefall_kernel::config::Words;
use freefall_system::{Desk, Internet, OwnWindows};
use freefall_voice::{Access, Permission};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

pub struct Mac {
    desk: Arc<dyn Desk>,
    own: OwnWindows,
    hands: Rc<Hands>,
    /// Where the eyes note down what they switch on in other apps.
    note: PathBuf,
    leaving: Leaving,
}

pub fn hands(layout: Layout, own: OwnWindows) -> io::Result<Hands> {
    Hands::start(move || {
        let desk = desk();
        let poster = Quartz::new(desk.clone(), layout);
        let workspace = MacWorkspace::new(desk.clone());
        Runner::new(desk, own, Box::new(poster), Box::new(workspace), Box::new(MacFrames))
    })
}

fn desk() -> Arc<dyn Desk> {
    Arc::new(freefall_system::Mac)
}

impl Mac {
    pub fn new(hands: Hands, own: OwnWindows, note: PathBuf) -> Mac {
        freefall_eyes::undo_a_crash(&note);
        Mac {
            desk: desk(),
            own,
            hands: Rc::new(hands),
            note,
            leaving: Leaving::default(),
        }
    }
}

impl freefall_app::Mac for Mac {
    fn desk(&self) -> Arc<dyn Desk> {
        self.desk.clone()
    }

    fn hands(&self) -> Rc<Hands> {
        self.hands.clone()
    }

    fn watch(&self, sight: Sight) -> (Running, UnboundedReceiver<Seen>) {
        let options = Options {
            note: Some(self.note.clone()),
            ..Options::default()
        };
        let work = self.hands.work();
        let acted = Box::new(move || work.last());
        let (eyes, seen) = freefall_eyes::watch(sight, options, self.desk.clone(), self.own.clone(), acted);
        let watching = Watching {
            eyes: Some(eyes),
            leaving: self.leaving.clone(),
        };
        (Box::new(watching), seen)
    }

    fn guard(&self) -> Result<(Rc<dyn Guard>, UnboundedReceiver<Takeover>), String> {
        let (tap, takeovers) = Tap::start(self.hands.brake())?;
        Ok((Rc::new(Listening(tap)), takeovers))
    }

    fn access(&self, permission: Permission) -> Access {
        permission.access()
    }

    fn allow(&self, permission: Permission) {
        permission.allow();
    }

    fn open_settings(&self, permission: Permission) {
        permission.open_settings();
    }

    fn apps(&self) -> Vec<String> {
        freefall_hands::installed_apps()
    }

    fn read_open(&self, into: &Words) {
        let (desk, into) = (self.desk.clone(), into.clone());
        thread::spawn(move || into.set(names_open_now(&*desk, None)));
    }

    fn clicks(&self) -> u32 {
        freefall_system::clicks()
    }

    fn is_locked(&self) -> bool {
        freefall_system::is_locked()
    }

    fn internet(&self) -> (Running, UnboundedReceiver<bool>) {
        let (told, news) = unbounded_channel();
        let running = Internet::watch(move |is_there| {
            let _ = told.send(is_there);
        });
        (Box::new(running), news)
    }

    fn copy(&self, text: &str) {
        let clipboard = NSPasteboard::generalPasteboard();
        clipboard.clearContents();
        // SAFETY: a name of the system, there for as long as the program runs.
        let kind = unsafe { NSPasteboardTypeString };
        clipboard.setString_forType(&NSString::from_str(text), kind);
    }
}

struct Watching {
    eyes: Option<Eyes>,
    leaving: Leaving,
}

impl Drop for Watching {
    fn drop(&mut self) {
        if let Some(eyes) = self.eyes.take() {
            self.leaving.start(|| eyes.close());
        }
    }
}

/// Eyes put back what they switched on in other apps, and nobody waits for
/// that before the app ends: before the last of these is gone.
#[derive(Clone, Default)]
struct Leaving(Rc<Threads>);

#[derive(Default)]
struct Threads(RefCell<Vec<JoinHandle<()>>>);

impl Leaving {
    fn start(&self, close: impl FnOnce() + Send + 'static) {
        let mut threads = self.0.0.borrow_mut();
        threads.retain(|one| !one.is_finished());
        // Without a thread to wait on, they are told to leave all the same.
        threads.extend(thread::Builder::new().name("leaving".into()).spawn(close));
    }
}

impl Drop for Threads {
    fn drop(&mut self) {
        for one in self.0.take() {
            let _ = one.join();
        }
    }
}

struct Listening(Tap);

impl Guard for Listening {
    fn heed(&self, busy: bool) {
        self.0.heed(busy);
    }

    fn tolerate(&self, tolerance: Tolerance) {
        self.0.tolerate(tolerance);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_app_does_not_end_before_the_eyes_have_closed() {
        let is_closed = Arc::new(AtomicBool::new(false));
        let (closed, leaving) = (is_closed.clone(), Leaving::default());
        let of_the_eyes = leaving.clone();
        of_the_eyes.start(move || {
            thread::sleep(Duration::from_millis(20));
            closed.store(true, Ordering::Relaxed);
        });
        drop(leaving);
        assert!(!is_closed.load(Ordering::Relaxed), "somebody else may close some");
        drop(of_the_eyes);
        assert!(is_closed.load(Ordering::Relaxed));
    }
}
