//! Files that only the user can read, and why one cannot be used.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io;
use std::path::Path;

/// Open a file to add to its end or to lock it. The file and its folder are
/// made when they are missing; a folder that is there keeps the rights its
/// owner gave it.
pub fn open(path: &Path) -> io::Result<File> {
    let mut folder = DirBuilder::new();
    let mut file = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        folder.mode(0o700);
        file.mode(0o600);
    }
    folder.recursive(true).create(path.parent().unwrap_or(path))?;
    // Windows locks a file only when it can be read or written anywhere.
    file.read(true).append(true).create(true).open(path)
}

/// The system's words without the number Rust adds: "Permission denied".
pub fn reason(error: &io::Error) -> String {
    let text = error.to_string();
    text.split(" (os error").next().unwrap_or(&text).to_owned()
}
