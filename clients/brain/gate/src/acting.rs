//! One agent acts on this computer at a time.
//!
//! A run that moves the pointer or types holds an exclusive lock on one file
//! in the user's home, whatever `data_dir` says. Two agents typing into the
//! same screen fight over it, and a model that types a Freefall command into
//! a terminal cannot start a second agent behind the first one's back, however
//! the command was typed.
//!
//! The Python brain takes the same lock on the same file (`flock` on macOS and
//! Linux, a byte-range lock that covers its first byte on Windows), so the two
//! exclude each other. The lock belongs to the open file: a run that crashes
//! or is killed lets go at once, and two sessions of one brain exclude each
//! other like two processes do.

use std::fmt;
use std::fs::{DirBuilder, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

/// Holds the lock until it is dropped.
#[derive(Debug)]
#[must_use = "the lock is let go when this is dropped"]
pub struct Acting(#[expect(dead_code, reason = "closing the file lets go of the lock")] File);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActingError {
    /// Another run holds the lock.
    AnotherAgent,
    /// The file cannot be opened or locked (a read-only home folder), so
    /// nobody can tell whether another run acts.
    Unavailable(String),
}

impl fmt::Display for ActingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActingError::AnotherAgent => f.write_str(
                "Another Freefall agent is acting on this computer. Stop it first (Esc twice, or Stop in the app), \
                 then try again.",
            ),
            ActingError::Unavailable(why) => write!(
                f,
                "Freefall cannot create its acting lock ({why}), so it will not act. Check that your home folder is \
                 writable, then try again."
            ),
        }
    }
}

impl std::error::Error for ActingError {}

/// Take the lock for a run that acts, or say at once why not. `home` is the
/// user's home folder, never a folder a command line can choose.
pub fn lock(home: &Path) -> Result<Acting, ActingError> {
    let unavailable = |e: io::Error| ActingError::Unavailable(reason(&e));
    let file = open(&lock_path(home)).map_err(unavailable)?;
    match file.try_lock() {
        Ok(()) => Ok(Acting(file)),
        Err(TryLockError::WouldBlock) => Err(ActingError::AnotherAgent),
        Err(TryLockError::Error(e)) => Err(unavailable(e)),
    }
}

fn lock_path(home: &Path) -> PathBuf {
    home.join(".freefall").join("acting.lock")
}

/// Only the user can read either: the folder also holds the brain's data.
fn open(path: &Path) -> io::Result<File> {
    let mut folder = DirBuilder::new();
    let mut file = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        folder.mode(0o700);
        file.mode(0o600);
    }
    folder.recursive(true).create(path.parent().unwrap_or(path))?;
    file.read(true).write(true).create(true).truncate(false).open(path)
}

/// The system's words without the number Rust adds: "Permission denied".
fn reason(error: &io::Error) -> String {
    let text = error.to_string();
    text.split(" (os error").next().unwrap_or(&text).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
}
