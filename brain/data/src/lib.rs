//! What Freefall keeps in files of the user, which nobody else can read: the
//! notes about apps, the logs of its sessions, the record of what they asked for,
//! the tokens of today, a report on their folder, what the Mac app found out about
//! itself, and what they say, if they want that recorded.

mod app_check;
mod entry;
mod folder;
mod kept;
mod lately;
mod moment;
mod notes;
mod record;
mod recordings;
mod run_log;
mod tokens;
mod tried;

use std::io::{self, Write, stderr};
use std::path::Path;

use freefall_kernel::private::reason;

pub use app_check::{AppCheck, Lack, SOME_APPS_ONLY};
pub use entry::{By, Did, End, Entry, Times, counted};
pub use folder::report;
pub use kept::without_texts;
pub use lately::Lately;
pub use moment::Moment;
pub use notes::{Notes, NotesError, same_app};
pub use record::Record;
pub use recordings::Recordings;
pub use run_log::RunLog;
pub use tokens::TokensToday;
pub use tried::{Tried, tried};

fn complain(file: &Path, error: &io::Error) {
    // An app that is gone reads nothing any more.
    let _ = writeln!(stderr(), "cannot write {}: {}", file.display(), reason(error));
}
