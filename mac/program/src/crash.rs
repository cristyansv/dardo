//! What is left when the app breaks. The report of macOS has no names of what
//! is in this program.

use std::fs::OpenOptions;
use std::io::Write;
use std::panic;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// From now on each panic adds a line to the file: when, and where in the
/// code. Not its words: they can hold what is on the screen.
pub fn write_down(file: PathBuf) {
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |panic| {
        before(panic);
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let place = panic.location().map(ToString::to_string).unwrap_or_default();
        let line = format!("{} {} {place}\n", since.as_secs(), env!("CARGO_PKG_VERSION"));
        let file = OpenOptions::new().create(true).append(true).open(&file);
        // Nobody is left who could be told.
        let _ = file.and_then(|mut file| file.write_all(line.as_bytes()));
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_leaves_its_place_and_not_its_words() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("crashes.log");
        write_down(file.clone());
        assert!(panic::catch_unwind(|| panic!("what somebody wrote")).is_err());
        let written = std::fs::read_to_string(file).unwrap();
        assert!(
            written.contains("src/crash.rs:") && !written.contains("wrote"),
            "{written}"
        );
    }
}
