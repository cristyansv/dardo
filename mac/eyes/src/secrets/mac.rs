//! The password rules on this Mac: who asks accessibility what, and on which
//! thread.

use std::path::{Path, PathBuf};
use std::process;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use freefall_system::{Answer, Desk, Handle, Node, Process};
use objc2::rc::autoreleasepool;
use objc2_application_services::AXIsProcessTrusted;

use super::focus::{self, Focus, Keys, Scope};
use super::probe::Probe;
use super::trees::{self, Trees};
use super::{Errand, Found, Looker, front, page, scan};
use crate::budget::{Budget, after};
use crate::hold::Hold;

/// How long a picture waits to know what has the keys.
const WAIT: Duration = Duration::from_millis(100);
/// How long one answer of an app may take, in seconds.
const PATIENCE: f32 = 0.08;
/// How long an app is looked through for its password fields.
const LOOK: Duration = Duration::from_millis(300);
/// How long an answer about the permission holds.
const TRUST: Duration = Duration::from_secs(1);

/// Of all that look: what one switches on in an app, the next one finds on.
static TREES: Mutex<Trees> = Mutex::new(Trees::new());

pub(crate) struct Accessibility {
    keys: Probe<Scope, Focus>,
    trust: Option<(bool, Instant)>,
    desk: Arc<dyn Desk>,
    found: Arc<dyn Fn(Found) + Send + Sync>,
}

impl Accessibility {
    /// `note`: the file for what [`undo_a_crash`] would have to undo.
    pub fn new(
        desk: Arc<dyn Desk>,
        note: Option<PathBuf>,
        found: impl Fn(Found) + Send + Sync + 'static,
    ) -> Accessibility {
        trees().open(note);
        let keys = MacKeys(desk.clone());
        let find = move |scope: Scope| {
            let show = |app, insist| trees().show(&quick(app), insist, &*keys.0, Instant::now());
            if let Some(app) = scope.app() {
                show(app, false);
            }
            let focus = focus::find(scope, &keys);
            if let Focus::HiddenPage(app) = focus {
                show(app, true);
            }
            focus
        };
        Accessibility {
            keys: Probe::new(find),
            trust: None,
            desk,
            found: Arc::new(found),
        }
    }

    fn is_allowed(&mut self, now: Instant) -> bool {
        let known = self.trust.filter(|(_, at)| now.duration_since(*at) < TRUST);
        // SAFETY: it takes nothing.
        let (is_allowed, _) = *self
            .trust
            .insert(known.unwrap_or_else(|| (unsafe { AXIsProcessTrusted() }, now)));
        is_allowed
    }
}

impl Looker for Accessibility {
    fn focus(&mut self, scope: Scope) -> Focus {
        if !self.is_allowed(Instant::now()) {
            return Focus::Unsure(Hold::NoAccess);
        }
        let focus = self.keys.ask(scope, WAIT);
        focus.unwrap_or(Focus::Unsure(Hold::FocusUnknown))
    }

    fn send(&mut self, errand: Errand) {
        let is_ours = matches!(errand, Errand::Scan(app) if app == own_pid());
        let priority = match errand {
            // No picture leaves before its answer, and the user waits for one.
            Errand::Check(_) => DispatchQoS::UserInitiated,
            Errand::Scan(_) => DispatchQoS::Utility,
        };
        let (desk, found) = (self.desk.clone(), self.found.clone());
        let work = move || autoreleasepool(|_| found(run(errand, &*desk)));
        if is_ours {
            // Only the main thread can tell of Freefall's own windows: another
            // one would wait for it with accessibility locked for everybody.
            DispatchQueue::main().exec_async(work);
        } else {
            let queue = GlobalQueueIdentifier::QualityOfService(priority);
            DispatchQueue::global_queue(queue).exec_async(work);
        }
    }
}

impl Drop for Accessibility {
    fn drop(&mut self) {
        trees().close(&*self.desk, quick);
    }
}

/// For when Freefall starts: what it left switched on in other apps when it
/// did not get to end.
pub(crate) fn undo_a_crash(note: &Path, desk: &dyn Desk) {
    trees::undo_a_crash(note, desk, quick);
}

fn run(errand: Errand, desk: &dyn Desk) -> Found {
    let is_late = after(LOOK);
    match errand {
        Errand::Scan(app) => {
            let root = quick(app);
            if app != own_pid() {
                trees().show(&root, false, desk, Instant::now());
            }
            Found::Fields(app, scan::scan(&root, Budget::new(scan::ELEMENTS, &is_late)))
        }
        Errand::Check(page) => {
            let found = page::check(&page, Budget::new(page::ELEMENTS, &is_late));
            Found::InPage(page, found)
        }
    }
}

struct MacKeys(Arc<dyn Desk>);

/// The app that gets what is typed, as far as anybody can tell, but never
/// Freefall. It asks accessibility, which may take a moment.
pub fn typing(desk: &Arc<dyn Desk>, scope: Scope) -> Option<i32> {
    focus::typing(scope, &MacKeys(desk.clone())).filter(|app| *app != own_pid())
}

impl Keys for MacKeys {
    fn app(&self) -> Answer<Handle> {
        Ok(self.0.typing()?.map(quick))
    }

    fn app_of(&self, pid: i32) -> Handle {
        quick(pid)
    }

    fn are_with(&self, front: i32) -> bool {
        front::has_the_keys(front, &self.0.windows(), own_pid(), Process::program)
    }

    fn are_secret(&self) -> bool {
        self.0.types_in_secret()
    }
}

fn quick(pid: i32) -> Handle {
    Arc::new(Node::app(pid).patient_throughout(PATIENCE))
}

fn trees() -> MutexGuard<'static, Trees> {
    TREES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn own_pid() -> i32 {
    process::id() as i32
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use freefall_system::testing::{FakeDesk, FakeElement};

    use super::super::ask::WEB_AREA;
    use super::*;

    /// On a busy Mac quiet work can take seconds, and the user would wait for
    /// a picture that long.
    #[test]
    fn what_a_picture_waits_for_is_no_quiet_work() {
        let (found, answers) = channel();
        let tells_its_priority = move |_| {
            let mut class = libc::qos_class_t::QOS_CLASS_UNSPECIFIED;
            // SAFETY: it only reads what this thread has.
            unsafe { libc::pthread_get_qos_class_np(libc::pthread_self(), &mut class, &mut 0) };
            let _ = found.send(class as u32);
        };
        let mut looker = Accessibility::new(Arc::new(FakeDesk::new()), None, tells_its_priority);
        looker.send(Errand::Check(FakeElement::new(WEB_AREA)));
        let priority = answers.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(
            priority >= libc::qos_class_t::QOS_CLASS_USER_INITIATED as u32,
            "{priority:#x}"
        );
    }

    /// Who asks it off the main thread waits for that one.
    #[test]
    fn nobody_asks_freefall_itself_where_the_user_types() {
        let on_screen = Arc::new(FakeDesk::new());
        let desk: Arc<dyn Desk> = on_screen.clone();
        let types = |app| {
            on_screen.say_who_types(Ok(Some(app)));
            typing(&desk, Scope::Screen { front: None })
        };
        assert_eq!((types(42), types(own_pid())), (Some(42), None));
    }
}
