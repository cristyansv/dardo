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
    use std::io::{BufRead, BufReader, Read, stdin};
    use std::process::{Command, Stdio};
    use std::{env, fs};

    use super::*;

    const HOLDER_HOME: &str = "FREEFALL_TEST_HOLDER_HOME";

    #[test]
    fn a_second_holder_is_refused_until_the_first_lets_go() {
        let home = tempfile::tempdir().unwrap();
        let first = lock(home.path()).unwrap();
        let refused = lock(home.path()).unwrap_err();
        assert_eq!(refused, ActingError::AnotherAgent);
        assert!(
            refused
                .to_string()
                .contains("Another Freefall agent is acting on this computer")
        );
        drop(first);
        assert!(lock(home.path()).is_ok(), "free again");
    }

    /// Not a test of its own: the other process of the test below.
    #[test]
    fn holder() {
        let Some(home) = env::var_os(HOLDER_HOME) else { return };
        let _held = lock(Path::new(&home)).unwrap();
        println!("held");
        let _ = stdin().read(&mut [0]);
    }

    #[test]
    fn a_killed_process_lets_go() {
        let home = tempfile::tempdir().unwrap();
        let mut holder = Command::new(env::current_exe().unwrap())
            .args(["acting::tests::holder", "--exact", "--nocapture"])
            .env(HOLDER_HOME, home.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(holder.stdout.take().unwrap()).lines();
        assert!(lines.any(|line| line.unwrap().contains("held")));
        assert_eq!(lock(home.path()).unwrap_err(), ActingError::AnotherAgent);
        holder.kill().unwrap();
        holder.wait().unwrap();
        assert!(lock(home.path()).is_ok(), "no clean exit, and the system still let go");
    }

    #[test]
    fn the_file_is_the_python_brains_and_only_the_users() {
        let home = tempfile::tempdir().unwrap();
        let _held = lock(home.path()).unwrap();
        let file = home.path().join(".freefall").join("acting.lock");
        assert!(file.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(file.parent().unwrap()), mode(&file)), (0o700, 0o600));
        }
    }

    #[test]
    fn a_home_nobody_can_write_to_refuses_and_says_so() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join(".freefall"), "a file where the folder would go").unwrap();
        let refused = lock(home.path()).unwrap_err();
        assert!(matches!(refused, ActingError::Unavailable(_)), "{refused:?}");
        let words = refused.to_string();
        assert!(words.contains("cannot create its acting lock (") && words.contains("home folder is writable"));
        assert!(!words.contains("os error"), "{words}");
    }
}
