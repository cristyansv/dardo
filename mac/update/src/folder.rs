//! Where a newer version waits, and what one version leaves for the next: a
//! folder that only the user can read.

use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use freefall_kernel::private;
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

use crate::version::Version;

/// With the app that takes the place of this one.
const NEXT: &str = "next";
/// With the app that had the place before.
const OLD: &str = "old";
/// `start.rs` has this name and the one above too.
const SKIPPED: &str = "skipped.json";

#[derive(Debug, Clone)]
pub struct Folder(PathBuf);

/// A version, and what is to be known of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub version: String,
    /// Why it is not tried again. Before it starts for the first time: why it
    /// would not be, if it never does.
    pub why: String,
    /// Live was on when the version before it ended.
    #[serde(default)]
    pub live: bool,
}

impl Folder {
    pub fn new(path: PathBuf) -> Folder {
        Folder(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn make(&self) -> io::Result<()> {
        DirBuilder::new().recursive(true).mode(0o700).create(&self.0)
    }

    /// A folder in it for what is only on its way. It goes when nobody needs
    /// it any more.
    pub fn parts(&self) -> io::Result<TempDir> {
        tempfile::Builder::new().prefix("part-").tempdir_in(&self.0)
    }

    /// The folder with the version that waits, if one does.
    pub fn next(&self) -> PathBuf {
        self.0.join(NEXT)
    }

    /// What is in this folder waits from now on.
    pub fn wait(&self, ready: &Path) -> io::Result<()> {
        self.drop_next();
        fs::rename(ready, self.next())
    }

    pub fn drop_next(&self) {
        let _ = fs::remove_dir_all(self.next());
    }

    /// The folder with the version that waited, where the old one goes.
    pub fn old(&self) -> io::Result<PathBuf> {
        let old = self.0.join(OLD);
        let _ = fs::remove_dir_all(&old);
        fs::rename(self.next(), &old)?;
        Ok(old)
    }

    /// For the version that takes the place of this one. It is there until
    /// that one starts.
    pub fn leave(&self, version: Version, live: bool) -> io::Result<PathBuf> {
        let name = left_for(version);
        self.write(&name, version, "it did not start", live)?;
        Ok(self.0.join(name))
    }

    /// What the version before this one left. Only one of those who ask gets
    /// it.
    pub fn take(&self, version: Version) -> Option<Note> {
        let name = left_for(version);
        let note = self.read(&name);
        fs::remove_file(self.0.join(name)).ok()?;
        note
    }

    /// Nothing stays that only the version before this one needed, or that
    /// never came to its end.
    pub fn tidy(&self) {
        let there = fs::read_dir(&self.0).into_iter().flatten().flatten();
        for thing in there.filter(|thing| thing.file_name() != NEXT && thing.file_name() != SKIPPED) {
            let _ = fs::remove_dir_all(thing.path());
        }
    }

    /// This version is not for this Mac, and is not fetched again.
    pub fn skip(&self, version: Version, why: &str) -> io::Result<()> {
        self.write(SKIPPED, version, why, false)
    }

    pub fn skips(&self, version: Version) -> bool {
        self.read(SKIPPED)
            .is_some_and(|note| note.version == version.to_string())
    }

    fn write(&self, name: &str, version: Version, why: &str, live: bool) -> io::Result<()> {
        let note = Note {
            version: version.to_string(),
            why: why.into(),
            live,
        };
        private::replace(&self.0.join(name), &serde_json::to_vec(&note)?)
    }

    fn read(&self, name: &str) -> Option<Note> {
        let text = fs::read(self.0.join(name)).ok()?;
        serde_json::from_slice(&text).ok()
    }
}

fn left_for(version: Version) -> String {
    format!("installed-{version}.json")
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn version(text: &str) -> Version {
        Version::read(text).unwrap()
    }

    fn made() -> (TempDir, Folder) {
        let home = tempfile::tempdir().unwrap();
        let folder = Folder::new(home.path().join("app/updates"));
        folder.make().unwrap();
        (home, folder)
    }

    /// What there is in it.
    fn names(folder: &Path) -> Vec<String> {
        let there = fs::read_dir(folder).unwrap();
        let mut names: Vec<_> = there
            .map(|thing| thing.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn comes(folder: &Folder, name: &str) {
        let parts = folder.parts().unwrap();
        let ready = parts.path().join("ready");
        fs::create_dir_all(ready.join(name)).unwrap();
        folder.wait(&ready).unwrap();
    }

    #[test]
    fn only_the_user_can_look_into_it() {
        let (_home, folder) = made();
        let mode = fs::metadata(folder.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        drop(folder.parts().unwrap());
        assert_eq!(names(folder.path()), [""; 0], "what is on its way does not stay");
    }

    #[test]
    fn a_newer_one_takes_the_place_of_the_one_that_waits() {
        let (_home, folder) = made();
        comes(&folder, "one");
        comes(&folder, "two");
        assert_eq!(names(&folder.next()), ["two"]);
        folder.drop_next();
        assert!(!folder.next().exists());
    }

    #[test]
    fn a_version_that_did_not_fit_is_known() {
        let (_home, folder) = made();
        assert!(!folder.skips(version("1.2.3")));
        folder.skip(version("1.2.3"), "it needs macOS 99.0").unwrap();
        assert!(folder.skips(version("1.2.3")) && !folder.skips(version("1.2.4")));
        fs::write(folder.path().join(SKIPPED), "not a note").unwrap();
        assert!(!folder.skips(version("1.2.3")));
    }

    #[test]
    fn one_version_leaves_a_note_for_the_next_and_what_it_needed_goes() {
        let (_home, folder) = made();
        assert_eq!(folder.take(version("1.2.3")), None);
        folder.skip(version("1.2.2"), "it did not start").unwrap();
        comes(&folder, "Tiny.app");
        assert_eq!(folder.old().unwrap(), folder.path().join("old"));
        folder.leave(version("1.2.3"), true).unwrap();
        comes(&folder, "Tiny.app");
        let part = folder.parts().unwrap().keep();
        assert!(part.exists());
        assert_eq!(folder.take(version("1.2.2")), None, "it is for another");
        assert!(folder.take(version("1.2.3")).unwrap().live);
        assert_eq!(folder.take(version("1.2.3")), None, "it is there once");
        folder.tidy();
        assert_eq!(names(folder.path()), ["next", "skipped.json"]);
    }
}
