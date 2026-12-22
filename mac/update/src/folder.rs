//! Where a newer version waits: a folder that only the user can read.

use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use freefall_kernel::private;
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

use crate::version::Version;

/// The app that takes the place of this one.
const NEXT: &str = "next";
const SKIPPED: &str = "skipped.json";

#[derive(Debug, Clone)]
pub struct Folder(PathBuf);

/// A version, and what is to be known of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Note {
    version: String,
    why: String,
}

impl Folder {
    pub fn new(path: PathBuf) -> Folder {
        Folder(path)
    }

    /// The folder with the version that waits, if there is one.
    pub fn next(&self) -> PathBuf {
        self.0.join(NEXT)
    }

    /// A folder in it for what is only on its way. It goes when nobody needs
    /// it any more.
    pub fn parts(&self) -> io::Result<TempDir> {
        DirBuilder::new().recursive(true).mode(0o700).create(&self.0)?;
        tempfile::Builder::new().prefix("part-").tempdir_in(&self.0)
    }

    /// What is in this folder waits from now on.
    pub fn wait(&self, ready: &Path) -> io::Result<()> {
        self.drop_next()?;
        fs::rename(ready, self.next())
    }

    pub fn drop_next(&self) -> io::Result<()> {
        match fs::remove_dir_all(self.next()) {
            Err(why) if why.kind() != io::ErrorKind::NotFound => Err(why),
            _ => Ok(()),
        }
    }

    /// This version is not for this Mac, and is not fetched again.
    pub fn skip(&self, version: Version, why: &str) -> io::Result<()> {
        self.write(SKIPPED, version, why)
    }

    pub fn skips(&self, version: Version) -> bool {
        self.read(SKIPPED)
            .is_some_and(|note| note.version == version.to_string())
    }

    fn write(&self, name: &str, version: Version, why: &str) -> io::Result<()> {
        let note = Note {
            version: version.to_string(),
            why: why.into(),
        };
        private::replace(&self.0.join(name), &serde_json::to_vec(&note)?)
    }

    fn read(&self, name: &str) -> Option<Note> {
        let text = fs::read(self.0.join(name)).ok()?;
        serde_json::from_slice(&text).ok()
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn only_the_user_can_look_into_it() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("app/updates");
        let parts = Folder::new(path.clone()).parts().unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        assert!(parts.path().starts_with(&path));
        let part = parts.path().to_owned();
        drop(parts);
        assert!(!part.exists());
    }

    #[test]
    fn a_newer_one_takes_the_place_of_the_one_that_waits() {
        let home = tempfile::tempdir().unwrap();
        let folder = Folder::new(home.path().into());
        for name in ["one", "two"] {
            let parts = folder.parts().unwrap();
            let ready = parts.path().join("ready");
            fs::create_dir_all(ready.join(name)).unwrap();
            folder.wait(&ready).unwrap();
        }
        let waits: Vec<_> = fs::read_dir(folder.next()).unwrap().collect();
        assert_eq!(waits.len(), 1);
        assert_eq!(waits[0].as_ref().unwrap().file_name(), "two");
        folder.drop_next().unwrap();
        folder.drop_next().unwrap();
        assert!(!folder.next().exists());
    }

    #[test]
    fn a_version_that_did_not_fit_is_known() {
        let home = tempfile::tempdir().unwrap();
        let folder = Folder::new(home.path().join("updates"));
        let version = |text| Version::read(text).unwrap();
        assert!(!folder.skips(version("1.2.3")));
        folder.skip(version("1.2.3"), "it needs macOS 99.0").unwrap();
        assert!(folder.skips(version("1.2.3")) && !folder.skips(version("1.2.4")));
        fs::write(home.path().join("updates/skipped.json"), "not a note").unwrap();
        assert!(!folder.skips(version("1.2.3")));
    }
}
