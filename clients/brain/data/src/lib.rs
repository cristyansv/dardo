//! What the brain keeps in files of the user, which nobody else can read: the
//! notes about apps, the logs of its sessions, and a report on their folder.

mod folder;
mod notes;
mod private;
mod run_log;

pub use folder::report;
pub use notes::{Notes, NotesError, same_app};
pub use run_log::RunLog;
