//! What the addresses of GitHub say.

use url::{Origin, Url};

use crate::signer::Signer;
use crate::version::Version;

/// The page of this app, which has its releases.
pub(crate) const REPOSITORY: &str = "https://github.com/manurueda/dardo";
/// The app, as `mac/program/package/release.sh` puts it there: as Apple has
/// checked it, and for whoever has one from before that, signed as theirs.
/// macOS ties what they allowed to the signature.
const CHECKED: &str = "Freefall-for-Mac.zip";
const LIKE_BEFORE: &str = "Freefall.zip";
/// GitHub keeps the files of releases at names under this one.
const FILES: &str = ".githubusercontent.com";

/// The releases of one repository, and the only places that are asked for them.
#[derive(Debug, Clone)]
pub struct Releases(Url);

/// A version that can be had, and its page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub page: Url,
}

/// What GitHub says of the latest release, by where it sends whoever asks.
#[derive(Debug, PartialEq, Eq)]
pub enum Latest {
    Is(Release),
    /// The repository has another name now. The answer is there.
    Ask(Url),
    /// There is none yet, or none that this app can read.
    Unknown,
}

impl Releases {
    pub fn of_this_app() -> Releases {
        Releases::of(REPOSITORY)
    }

    /// `repository`: the address of its page, without a slash at its end.
    pub fn of(repository: &str) -> Releases {
        Releases(Url::parse(&format!("{repository}/releases/latest")).expect("an address"))
    }

    pub fn latest(&self) -> &Url {
        &self.0
    }

    /// `None`: it leads away from GitHub.
    pub fn read(&self, sent_to: Url) -> Option<Latest> {
        if sent_to.origin() != self.home() {
            return None;
        }
        let path = sent_to.path();
        if path.ends_with("/releases/latest") {
            return Some(Latest::Ask(sent_to));
        }
        let version = path.rsplit_once("/releases/tag/v").map(|(_, version)| version);
        Some(match version.and_then(Version::read) {
            Some(version) => Latest::Is(Release { version, page: sent_to }),
            None => Latest::Unknown,
        })
    }

    /// Whether a file of a release can come from there. Nobody else is asked,
    /// wherever GitHub sends one.
    pub fn has_files(&self, at: &Url) -> bool {
        let is_file_host = |host: &str| host.ends_with(FILES);
        at.origin() == self.home() || (at.scheme() == "https" && at.host_str().is_some_and(is_file_host))
    }

    /// With its protocol: what GitHub has over https never comes without it.
    fn home(&self) -> Origin {
        self.0.origin()
    }
}

impl Release {
    /// The app for whoever has one of that signer.
    pub fn file(&self, signer: &Signer) -> Url {
        let mut file = self.page.clone();
        let folder = self.page.path().replacen("/releases/tag/", "/releases/download/", 1);
        let name = if signer.is_known_to_apple() {
            CHECKED
        } else {
            LIKE_BEFORE
        };
        file.set_path(&format!("{folder}/{name}"));
        file
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(sent_to: &str) -> Option<Latest> {
        Releases::of_this_app().read(Url::parse(sent_to).unwrap())
    }

    #[test]
    fn the_latest_one_is_in_the_address() {
        let releases = Releases::of_this_app();
        assert_eq!(
            releases.latest().as_str(),
            "https://github.com/manurueda/dardo/releases/latest"
        );
        let page = "https://github.com/manurueda/dardo/releases/tag/v1.2.3";
        let Some(Latest::Is(release)) = says(page) else {
            panic!("{:?}", says(page));
        };
        assert_eq!((&*release.version.to_string(), release.page.as_str()), ("1.2.3", page));
    }

    #[test]
    fn the_app_that_comes_is_signed_as_the_one_that_is_there() {
        let page = Url::parse("https://github.com/manurueda/dardo/releases/tag/v1.2.3").unwrap();
        let version = Version::read("1.2.3").unwrap();
        let release = Release { version, page };
        for (requirement, file) in [
            ("anchor apple generic", "Freefall-for-Mac.zip"),
            (r#"certificate leaf = H"d40bfc3f""#, "Freefall.zip"),
        ] {
            let signer = Signer::read(&format!("designated => {requirement}")).unwrap();
            let folder = "https://github.com/manurueda/dardo/releases/download/v1.2.3";
            assert_eq!(release.file(&signer).as_str(), format!("{folder}/{file}"));
        }
    }

    #[test]
    fn a_repository_can_move_and_can_have_no_release() {
        let moved = "https://github.com/manurueda/other/releases/latest";
        assert_eq!(says(moved), Some(Latest::Ask(Url::parse(moved).unwrap())));
        for none in [
            "https://github.com/manurueda/dardo/releases",
            "https://github.com/manurueda/dardo/releases/tag/python-and-swift",
            "https://github.com/manurueda/dardo/releases/tag/v1.2.3-beta",
            "https://github.com/login",
        ] {
            assert_eq!(says(none), Some(Latest::Unknown), "{none}");
        }
    }

    #[test]
    fn whatever_leads_away_from_github_is_not_followed() {
        for away in [
            "http://github.com/manurueda/dardo/releases/tag/v1.2.3",
            "https://github.com.example.org/manurueda/dardo/releases/tag/v1.2.3",
            "https://github.com@example.org/manurueda/dardo/releases/tag/v1.2.3",
            "https://github.com:8443/manurueda/dardo/releases/tag/v1.2.3",
            "https://files.githubusercontent.com/manurueda/dardo/releases/tag/v1.2.3",
        ] {
            assert_eq!(says(away), None, "{away}");
        }
    }

    #[test]
    fn a_file_comes_from_github_alone() {
        let has = |at: &str| Releases::of_this_app().has_files(&Url::parse(at).unwrap());
        assert!(has(
            "https://github.com/manurueda/dardo/releases/download/v1.2.3/Freefall.zip"
        ));
        assert!(has(
            "https://release-assets.githubusercontent.com/some/file?with=a&signature"
        ));
        for other in [
            "http://github.com/manurueda/dardo/releases/download/v1.2.3/Freefall.zip",
            "http://release-assets.githubusercontent.com/some/file",
            "https://githubusercontent.com.example.org/some/file",
            "https://notgithubusercontent.com/some/file",
            "https://example.org/a.githubusercontent.com",
            "file:///etc/hosts",
        ] {
            assert!(!has(other), "{other}");
        }
    }
}
