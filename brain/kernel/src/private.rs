//! Files that only the user can read, and why one cannot be used.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::thread;
use std::time::Duration;

/// Open a file to add to its end or to lock it, made when it is missing.
pub fn open(path: &Path) -> io::Result<File> {
    let mut file = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    make_folder(path)?;
    // Windows locks a file only when it can be read or written anywhere.
    file.read(true).append(true).create(true).open(path)
}

/// Give a file this text. A reader finds the old one or the new one, never a
/// part of one.
pub fn replace(path: &Path, text: &[u8]) -> io::Result<()> {
    make_folder(path)?;
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".");
    let mut new = tempfile::Builder::new()
        .prefix(&name)
        .suffix(".tmp")
        .tempfile_in(folder(path))?;
    new.write_all(text)?;
    let new = new.into_temp_path();
    when_closed(|| fs::rename(&new, path))
}

/// It may be gone already.
pub fn delete(path: &Path) -> io::Result<()> {
    match when_closed(|| fs::remove_file(path)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The system's words without the number Rust adds: "Permission denied".
pub fn reason(error: &io::Error) -> String {
    let text = error.to_string();
    text.split(" (os error").next().unwrap_or(&text).to_owned()
}

/// A folder that is there keeps the rights its owner gave it.
fn make_folder(of: &Path) -> io::Result<()> {
    let mut new = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
    new.recursive(true).create(folder(of))
}

fn folder(of: &Path) -> &Path {
    let named = of.parent().filter(|folder| !folder.as_os_str().is_empty());
    named.unwrap_or(Path::new("."))
}

/// Windows does not replace or delete a file that another program has open
/// ("access denied" and "in use"). A virus scanner closes it in a moment.
fn when_closed(change: impl Fn() -> io::Result<()>) -> io::Result<()> {
    for wait in [1, 4, 16, 32, 64] {
        match change() {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => thread::sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    change()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn a_file_is_replaced_whole_and_deleted_once() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("made/for/it.json");
        for text in ["a long text", "short"] {
            replace(&path, text.as_bytes()).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        let left = fs::read_dir(folder(&path)).unwrap().count();
        assert_eq!(left, 1, "nothing of the writing stays");
        delete(&path).unwrap();
        delete(&path).unwrap();
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_them() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        for path in ["one/replaced", "two/opened"].map(|name| home.path().join(name)) {
            match path.ends_with("opened") {
                true => drop(open(&path).unwrap()),
                false => replace(&path, b"mine").unwrap(),
            }
            assert_eq!((mode(folder(&path)), mode(&path)), (0o700, 0o600));
        }
    }

    #[test]
    fn a_system_error_is_told_in_words() {
        assert_eq!(reason(&io::Error::from_raw_os_error(2)), "No such file or directory");
        assert_eq!(reason(&io::Error::other("mine")), "mine");
    }

    #[test]
    fn a_file_that_another_program_has_open_is_tried_again() {
        let fails = |times: usize, code: i32| {
            let tried = Cell::new(0);
            let done = when_closed(|| {
                tried.set(tried.get() + 1);
                if tried.get() > times {
                    return Ok(());
                }
                Err(io::Error::from_raw_os_error(code))
            });
            (done.is_ok(), tried.get())
        };
        assert_eq!(fails(2, 5), (true, 3));
        assert_eq!(fails(2, 32), (true, 3));
        assert_eq!(fails(usize::MAX, 32), (false, 6), "it does not wait forever");
        assert_eq!(fails(2, 13), (false, 1), "nothing else gets better by waiting");
    }
}
