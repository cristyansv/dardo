//! What Dardo keeps in files of the user, which nobody else can read: the
//! notes about apps, the logs of its sessions, a report on their folder, and
//! what the Mac app found out about itself.

mod app_check;
mod folder;
mod notes;
mod run_log;

pub use app_check::{AppCheck, Lack, SOME_APPS_ONLY};
pub use folder::report;
pub use notes::{Notes, NotesError, same_app};
pub use run_log::RunLog;
