//! A socket in a folder that only the user can open.

use std::fs::{self, DirBuilder, Permissions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustix::process::getuid;
use tokio::net::{UnixListener, UnixStream};

const PRIVATE: u32 = 0o700;
const OTHERS: u32 = 0o077;
const OTHERS_WRITE: u32 = 0o022;

pub struct Door {
    listener: UnixListener,
}

impl Door {
    pub async fn open(home: &Path, port: u16) -> io::Result<Door> {
        let path = path(home, port);
        make_private(path.parent().expect("it is in a folder"))?;
        // A brain that did not end by itself leaves it behind. Whoever has
        // the port is the only one.
        if fs::symlink_metadata(&path).is_ok_and(|file| file.file_type().is_socket()) {
            fs::remove_file(&path)?;
        }
        Ok(Door {
            listener: UnixListener::bind(path)?,
        })
    }

    pub async fn next(&self) -> io::Result<UnixStream> {
        self.listener.accept().await.map(|(stream, _)| stream)
    }

    /// Whoever opens the folder is the user.
    pub fn token(&self) -> Option<&str> {
        None
    }
}

pub async fn knock(home: &Path, port: u16) -> Option<(UnixStream, Option<String>)> {
    let stream = UnixStream::connect(path(home, port)).await.ok()?;
    Some((stream, None))
}

fn path(home: &Path, port: u16) -> PathBuf {
    home.join(".freefall").join(format!("control-{port}.sock"))
}

fn make_private(folder: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(PRIVATE).create(folder) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let found = fs::metadata(folder)?;
    let open_to = found.mode() & OTHERS;
    if found.uid() != getuid().as_raw() || open_to & OTHERS_WRITE != 0 {
        let why = "~/.freefall must be private (0700)";
        return Err(io::Error::new(ErrorKind::PermissionDenied, why));
    }
    // Others could read it but never write to it, so nothing in it is theirs.
    if open_to != 0 {
        fs::set_permissions(folder, Permissions::from_mode(PRIVATE))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_only_for_the_user() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".freefall");
        let mode = || fs::metadata(&folder).unwrap().mode() & 0o777;
        make_private(&folder).unwrap();
        assert_eq!(mode(), 0o700);
        // An older version made it like any other folder.
        fs::set_permissions(&folder, Permissions::from_mode(0o755)).unwrap();
        make_private(&folder).unwrap();
        assert_eq!(mode(), 0o700);
        fs::set_permissions(&folder, Permissions::from_mode(0o777)).unwrap();
        assert!(
            make_private(&folder)
                .unwrap_err()
                .to_string()
                .contains("must be private")
        );
    }

    #[tokio::test]
    async fn what_a_killed_brain_left_behind_is_replaced() {
        let home = tempfile::tempdir().unwrap();
        drop(Door::open(home.path(), 1).await.unwrap());
        assert!(path(home.path(), 1).exists());
        assert!(knock(home.path(), 1).await.is_none());
        let _door = Door::open(home.path(), 1).await.unwrap();
        assert!(knock(home.path(), 1).await.is_some());
    }
}
