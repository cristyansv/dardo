//! What came: whether it is the app it should be. Nothing in it runs before
//! that is known.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use crate::signer::Signer;
use crate::this_mac::Mac;
use crate::tool::run;
use crate::version::Version;

/// What a newer version has to be.
#[derive(Clone)]
pub struct Check {
    pub version: Version,
    /// Of the app that runs.
    pub signer: Signer,
    pub mac: Arc<dyn Mac>,
}

impl Check {
    /// The app in that folder, if it is the right one. An error is what is
    /// wrong with it. It takes a moment: every byte of it is read.
    pub fn find(&self, folder: &Path) -> Result<PathBuf, String> {
        let app = only_app(folder)?;
        self.mac.verify(&app, &self.signer)?;
        // What it says of itself is worth something now.
        fits(&facts(&app)?, self.version, &macos()?)?;
        Ok(app)
    }
}

/// What an app says of itself. Its signature covers that too.
struct Facts {
    version: String,
    /// The oldest macOS it runs on, such as "14.0".
    needs: String,
}

/// `ditto` leaves no file outside of that folder, whatever is in the zip.
pub fn unpack(zip: &Path, into: &Path) -> Result<(), String> {
    run(Command::new("/usr/bin/ditto").args(["-x", "-k"]).args([zip, into])).map(drop)
}

/// The one thing in a folder, if it is an app.
fn only_app(folder: &Path) -> Result<PathBuf, String> {
    let there: Vec<_> = fs::read_dir(folder)
        .and_then(Iterator::collect)
        .map_err(|why| why.to_string())?;
    match &there[..] {
        // A link is none: it can lead anywhere.
        [one] if one.file_type().is_ok_and(|kind| kind.is_dir()) && is_app(&one.path()) => Ok(one.path()),
        _ => Err("it is not one app and nothing else".into()),
    }
}

fn is_app(folder: &Path) -> bool {
    folder.extension().is_some_and(|end| end == "app")
}

fn facts(app: &Path) -> Result<Facts, String> {
    let list = app.join("Contents/Info.plist");
    let says = |key| {
        let mut plutil = Command::new("/usr/bin/plutil");
        run(plutil.args(["-extract", key, "raw", "-o", "-"]).arg(&list))
    };
    Ok(Facts {
        version: says("CFBundleShortVersionString")?,
        needs: says("LSMinimumSystemVersion")?,
    })
}

/// Of this Mac, such as "27.0".
fn macos() -> Result<String, String> {
    run(Command::new("/usr/bin/sw_vers").arg("-productVersion"))
}

/// Whether it is the version it came as, and runs on this macOS.
fn fits(facts: &Facts, wanted: Version, macos: &str) -> Result<(), String> {
    let Facts { version, needs } = facts;
    if *version != wanted.to_string() {
        return Err(format!("it came as {wanted} and is {version}"));
    }
    match (numbers(needs), numbers(macos)) {
        (Some(needs), Some(macos)) if needs <= macos => Ok(()),
        _ => Err(format!("it needs macOS {needs}, and this is {macos}")),
    }
}

/// "14.0" is the same as "14" and as "14.0.0".
fn numbers(version: &str) -> Option<Vec<u32>> {
    let mut numbers: Vec<u32> = version
        .split('.')
        .map(|number| number.parse().ok())
        .collect::<Option<_>>()?;
    while numbers.last() == Some(&0) {
        numbers.pop();
    }
    Some(numbers)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn fits_as(version: &str, needs: &str, macos: &str) -> bool {
        let facts = Facts {
            version: version.into(),
            needs: needs.into(),
        };
        fits(&facts, Version::read("1.2.3").unwrap(), macos).is_ok()
    }

    #[test]
    fn it_has_to_be_the_version_it_came_as() {
        assert!(fits_as("1.2.3", "14.0", "27.0"));
        // An old one, which the author signed too, in the place of a new one.
        for other in ["1.2.2", "1.2.4", "1.2", ""] {
            assert!(!fits_as(other, "14.0", "27.0"), "{other}");
        }
    }

    #[test]
    fn it_has_to_run_on_this_macos() {
        for (needs, macos) in [
            ("14.0", "14"),
            ("14", "14.0"),
            ("14.5", "14.10"),
            ("14.5.0", "14.5"),
            ("14.5.1", "15.0"),
        ] {
            assert!(fits_as("1.2.3", needs, macos), "{needs} on {macos}");
        }
        for (needs, macos) in [
            ("14.5.1", "14.5"),
            ("14.10", "14.9.9"),
            ("28.0", "27.9"),
            ("soon", "27.0"),
            ("", "27.0"),
        ] {
            assert!(!fits_as("1.2.3", needs, macos), "{needs} on {macos}");
        }
    }

    #[test]
    fn exactly_one_app_has_to_come() {
        let folder = |names: &[&str]| {
            let folder = tempfile::tempdir().unwrap();
            for name in names {
                fs::create_dir(folder.path().join(name)).unwrap();
            }
            folder
        };
        let one = folder(&["Freefall.app"]);
        assert_eq!(only_app(one.path()), Ok(one.path().join("Freefall.app")));
        for others in [
            &[][..],
            &["Freefall"],
            &["Freefall.app", "Other.app"],
            &["Freefall.app", ".hidden"],
        ] {
            assert!(only_app(folder(others).path()).is_err(), "{others:?}");
        }
        let link = folder(&[]);
        symlink(one.path().join("Freefall.app"), link.path().join("Freefall.app")).unwrap();
        assert!(only_app(link.path()).is_err(), "a link to an app");
        let file = folder(&[]);
        fs::write(file.path().join("Freefall.app"), "a file").unwrap();
        assert!(only_app(file.path()).is_err(), "a file with the name of an app");
    }
}
