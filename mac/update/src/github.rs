//! Asks GitHub for the latest release, and gets its file. A request says which
//! program asks and nothing of the user or their Mac.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use freefall_http::Http;
use reqwest::Response;
use reqwest::header::LOCATION;
use url::Url;

use crate::release::{Latest, Release, Releases};

/// The app takes 32 MB on the disk.
const LIMIT: usize = 100 << 20;
const REDIRECTS: usize = 5;

/// Why there is no newer version here yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    /// It may go better the next time: there is no network, or no space.
    ForNow,
    /// The same would come of it again, because of this.
    ForGood(String),
}

pub struct GitHub {
    http: Http,
    releases: Releases,
    limit: usize,
}

enum Answer {
    SentTo(Url),
    Is(Response),
}

impl GitHub {
    pub fn new(releases: Releases) -> GitHub {
        GitHub {
            http: Http::new(),
            releases,
            limit: LIMIT,
        }
    }

    /// One small request, and an answer without a body.
    pub async fn latest(&self) -> Result<Option<Release>, Failed> {
        let mut at = self.releases.latest().clone();
        for _ in 0..REDIRECTS {
            let Answer::SentTo(url) = self.ask(&at).await? else {
                break;
            };
            match self.releases.read(url) {
                Some(Latest::Is(release)) => return Ok(Some(release)),
                Some(Latest::Ask(moved)) => at = moved,
                Some(Latest::Unknown) | None => break,
            }
        }
        Ok(None)
    }

    pub async fn get(&self, release: &Release, to: &Path) -> Result<(), Failed> {
        let mut at = release.file();
        for _ in 0..REDIRECTS {
            if !self.releases.has_files(&at) {
                break;
            }
            match self.ask(&at).await? {
                Answer::SentTo(url) => at = url,
                Answer::Is(answer) => return self.save(answer, to).await,
            }
        }
        Err(Failed::ForGood("its file is not on GitHub".into()))
    }

    async fn ask(&self, url: &Url) -> Result<Answer, Failed> {
        let answer = self.http.send(self.http.get(url.as_str())).await;
        let answer = answer.map_err(|_| Failed::ForNow)?;
        if !answer.status().is_redirection() {
            return Ok(Answer::Is(answer));
        }
        let to = answer.headers().get(LOCATION).and_then(|to| to.to_str().ok());
        let to = to.and_then(|to| url.join(to).ok());
        to.map(Answer::SentTo).ok_or(Failed::ForNow)
    }

    async fn save(&self, mut answer: Response, to: &Path) -> Result<(), Failed> {
        let mut file = File::create(to).map_err(|_| Failed::ForNow)?;
        let mut size = 0;
        while let Some(piece) = answer.chunk().await.map_err(|_| Failed::ForNow)? {
            size += piece.len();
            if size > self.limit {
                return Err(Failed::ForGood("its file is too large".into()));
            }
            file.write_all(&piece).map_err(|_| Failed::ForNow)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use freefall_http::testing::{Answer, StubServer};
    use tempfile::TempDir;

    use super::*;

    const REPOSITORY: &str = "/manurueda/dardo";

    fn at(server: &StubServer) -> GitHub {
        GitHub::new(Releases::of(&server.url(REPOSITORY)))
    }

    fn sent_to(place: &str) -> Answer {
        Answer::status(302, "").header("location", place)
    }

    fn release(server: &StubServer) -> Release {
        let page = server.url(&format!("{REPOSITORY}/releases/tag/v1.2.3"));
        match Releases::of(&server.url(REPOSITORY)).read(Url::parse(&page).unwrap()) {
            Some(Latest::Is(release)) => release,
            other => panic!("{other:?}"),
        }
    }

    fn paths(server: &StubServer) -> Vec<String> {
        server.requests().into_iter().map(|request| request.path).collect()
    }

    async fn get(github: &GitHub, release: &Release) -> (TempDir, Result<Vec<u8>, Failed>) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("app.zip");
        let got = github.get(release, &file).await;
        (folder, got.map(|()| fs::read(file).unwrap()))
    }

    #[tokio::test(flavor = "local")]
    async fn one_request_finds_the_latest_release_and_says_nothing_of_the_user() {
        let server = StubServer::start([sent_to("/manurueda/dardo/releases/tag/v1.2.3")]);
        let latest = at(&server).latest().await.unwrap();
        assert_eq!(latest, Some(release(&server)));
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        let asked = &requests[0];
        assert_eq!(
            (&*asked.method, &*asked.path),
            ("GET", "/manurueda/dardo/releases/latest")
        );
        assert!(asked.body.is_empty());
        let agent = asked.header("user-agent").unwrap();
        assert_eq!(agent, concat!("freefall/", env!("CARGO_PKG_VERSION")));
        for name in ["authorization", "cookie", "referer", "from"] {
            assert_eq!(asked.header(name), None, "{name}");
        }
    }

    #[tokio::test(flavor = "local")]
    async fn it_follows_the_repository_to_its_new_name() {
        let moved = sent_to("/manurueda/other/releases/latest");
        let server = StubServer::start([moved, sent_to("/manurueda/other/releases/tag/v1.2.3")]);
        let latest = at(&server).latest().await.unwrap().unwrap();
        assert_eq!(latest.version.to_string(), "1.2.3");
        assert!(latest.page.path().starts_with("/manurueda/other/"));
    }

    #[tokio::test(flavor = "local")]
    async fn without_a_release_there_is_none_and_the_page_is_not_read() {
        let places = [
            "/manurueda/dardo/releases",
            "https://github.com/manurueda/dardo/releases/tag/v1.2.3",
        ];
        for place in places {
            let server = StubServer::start([sent_to(place), Answer::ok("a page")]);
            assert_eq!(at(&server).latest().await, Ok(None), "{place}");
            assert_eq!(server.requests().len(), 1);
        }
    }

    #[tokio::test(flavor = "local")]
    async fn when_nobody_answers_it_is_only_for_now() {
        let gone = StubServer::start([]);
        assert_eq!(at(&gone).latest().await, Err(Failed::ForNow));
        let broken = StubServer::start([Answer::status(503, "later")]);
        assert_eq!(at(&broken).latest().await, Err(Failed::ForNow));
        // The release is there before its file is.
        let early = StubServer::start([Answer::status(404, "Not Found")]);
        let (_folder, got) = get(&at(&early), &release(&early)).await;
        assert_eq!(got, Err(Failed::ForNow));
    }

    #[tokio::test(flavor = "local")]
    async fn the_file_comes_from_where_github_keeps_it() {
        let server = StubServer::start([sent_to("/kept/here?signature=1"), Answer::ok("the app")]);
        let (_folder, got) = get(&at(&server), &release(&server)).await;
        assert_eq!(got.unwrap(), b"the app");
        let asked = [
            "/manurueda/dardo/releases/download/v1.2.3/Freefall.zip",
            "/kept/here?signature=1",
        ];
        assert_eq!(paths(&server), asked);
    }

    #[tokio::test(flavor = "local")]
    async fn nobody_else_is_asked_for_the_file() {
        let other = StubServer::start([Answer::ok("another app")]);
        let server = StubServer::start([sent_to(&other.url("/Freefall.zip"))]);
        let (_folder, got) = get(&at(&server), &release(&server)).await;
        assert!(matches!(got, Err(Failed::ForGood(_))), "{got:?}");
        assert!(other.requests().is_empty());
    }

    #[tokio::test(flavor = "local")]
    async fn a_file_without_an_end_is_not_read_to_it() {
        let server = StubServer::start([Answer::ok("eight by"), Answer::ok("nine byte")]);
        let mut github = at(&server);
        github.limit = 8;
        let (_folder, fits) = get(&github, &release(&server)).await;
        assert_eq!(fits.unwrap(), b"eight by");
        let (_folder, more) = get(&github, &release(&server)).await;
        assert_eq!(more, Err(Failed::ForGood("its file is too large".into())));
    }
}
