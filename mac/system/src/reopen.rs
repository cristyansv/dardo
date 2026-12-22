//! Opens an app once a program is gone: this one opens itself again so, after
//! an update or when macOS wants a permission to begin. A shell does it, which
//! goes on when this program ends.

use std::ffi::OsStr;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};

/// Who quits is gone soon. For a moment after that macOS still thinks that the
/// app runs, and `open` fails.
const OPEN: &str = r#"
gone=$1 open=$2 app=$3
shift 3
for _ in $(seq 600); do
  kill -0 "$gone" || break
  sleep 0.1
done
kill -0 "$gone" && exit
for _ in $(seq 50); do
  "$open" -g "$app" && break
  sleep 0.2
done
"#;

pub struct Reopen {
    /// The program that has to be gone first. When it stays, nothing happens.
    pub after: u32,
    /// What opens the app. A test has its own.
    pub with: PathBuf,
}

/// When this program is gone.
impl Default for Reopen {
    fn default() -> Reopen {
        Reopen {
            after: process::id(),
            with: "/usr/bin/open".into(),
        }
    }
}

impl Reopen {
    /// Behind the other windows. `then` is what the shell does after that: it
    /// has `$app` and `$open`, and these as `$1` and on.
    pub fn open(&self, app: &Path, then: &str, with: &[&OsStr]) -> io::Result<()> {
        // The shell in the background is nobody's child, and in no group that
        // ends with this program.
        let script = format!("({OPEN}{then}\n) &");
        let started = Command::new("/bin/sh")
            .args(["-c", &script, "sh", &self.after.to_string()])
            .arg(&self.with)
            .arg(app)
            .args(with)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .status()?;
        match started.success() {
            true => Ok(()),
            false => Err(io::Error::other(format!("the shell said {started}"))),
        }
    }
}
