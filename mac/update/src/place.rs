//! The place of the app, where another one can take over.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rustix::fs::{Access, CWD, RenameFlags, access, renameat_with};

/// Whether this app may put another one in its place, out of that folder. It
/// may not on a disk image, nor where macOS runs an app from that was not
/// moved out of the downloads, nor when somebody else owns it.
pub fn is_free(app: &Path, folder: &Path) -> bool {
    let is_ours = |path: &Path| access(path, Access::WRITE_OK).is_ok();
    let disk = |path: &Path| fs::metadata(path).map(|about| about.dev()).ok();
    app.parent()
        .is_some_and(|around| is_ours(around) && is_ours(app) && disk(around) == disk(folder))
}

/// Both at once: there is never no app, and never half of one.
pub fn swap(one: &Path, other: &Path) -> io::Result<()> {
    Ok(renameat_with(CWD, one, CWD, other, RenameFlags::EXCHANGE)?)
}

#[cfg(test)]
mod tests {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn an_app_can_only_be_replaced_where_the_user_may_write() {
        let home = tempfile::tempdir().unwrap();
        let (around, folder) = (home.path().join("Applications"), home.path().join("updates"));
        let app = around.join("Tiny.app");
        fs::create_dir_all(&app).unwrap();
        fs::create_dir(&folder).unwrap();
        assert!(is_free(&app, &folder));
        for closed in [&around, &app] {
            fs::set_permissions(closed, Permissions::from_mode(0o500)).unwrap();
            assert!(!is_free(&app, &folder), "{closed:?}");
            fs::set_permissions(closed, Permissions::from_mode(0o700)).unwrap();
        }
        assert!(!is_free(&home.path().join("gone/Tiny.app"), &folder));
        assert!(!is_free(&app, Path::new("/dev")), "it is on another disk");
    }

    #[test]
    fn two_apps_change_places() {
        let home = tempfile::tempdir().unwrap();
        let at = |name: &str| home.path().join(name);
        for name in ["old", "new"] {
            fs::create_dir(at(name)).unwrap();
            fs::write(at(name).join("is"), name).unwrap();
        }
        swap(&at("old"), &at("new")).unwrap();
        assert_eq!(fs::read_to_string(at("old/is")).unwrap(), "new");
        assert_eq!(fs::read_to_string(at("new/is")).unwrap(), "old");
        assert!(swap(&at("old"), &at("none")).is_err());
        assert_eq!(fs::read_to_string(at("old/is")).unwrap(), "new", "it is still there");
    }
}
