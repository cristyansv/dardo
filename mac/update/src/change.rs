//! The version that waits takes the place of the app that runs.

use std::ffi::OsStr;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use crate::folder::Folder;
use crate::package::Check;
use crate::place::swap;
use crate::this_mac::Mac;

pub struct Change {
    /// The one that runs.
    pub app: PathBuf,
    pub folder: Folder,
    /// What the one that waits has to be.
    pub check: Check,
    pub mac: Arc<dyn Mac>,
    /// Whether Live is on now.
    pub live: bool,
}

/// Why everything is as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// What waited is not the right app any more, and is gone.
    Wrong,
    /// macOS does not let this app do it.
    NotOurs,
}

impl Change {
    pub fn make(self) -> Result<(), Kept> {
        // It may have waited for days since it was checked.
        let Ok(waits) = self.check.find(&self.folder.next()) else {
            self.folder.drop_next();
            return Err(Kept::Wrong);
        };
        self.trade(waits.file_name().unwrap_or_default())
            .map_err(|_| Kept::NotOurs)
    }

    fn trade(&self, name: &OsStr) -> io::Result<()> {
        let note = self.folder.leave(self.check.version, self.live)?;
        // The old one goes where the newer one was.
        let other = self.folder.old()?.join(name);
        swap(&self.app, &other)?;
        self.mac.open_later(&self.app, &note).inspect_err(|_| {
            let _ = swap(&self.app, &other);
        })
    }
}
