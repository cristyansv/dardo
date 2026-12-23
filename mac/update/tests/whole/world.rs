//! A folder with an app, and a server with a newer one. The apps are real, but
//! that they do nothing, and `codesign` signs them for nobody.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

use freefall_http::testing::{Answer, StubServer};
use freefall_update::{Mac, Releases, Setting, Signer, ThisMac, Update, Updater, Version};
use futures_util::future::{self, LocalBoxFuture};
use futures_util::stream::{LocalBoxStream, poll_fn};
use futures_util::{FutureExt, StreamExt};
use tempfile::TempDir;

pub const OURS: &str = "org.example.tiny";
const REPOSITORY: &str = "/manurueda/dardo";

pub struct World {
    pub home: TempDir,
    pub mac: Arc<TestMac>,
}

/// The real one, but that the test says who signed the app that runs, and that
/// only the test lets time go by.
#[derive(Default)]
pub struct TestMac {
    time: Arc<Mutex<Time>>,
    /// Of the app that runs.
    pub signer: Mutex<Option<Signer>>,
    /// How many times it was asked for that.
    pub signer_read: AtomicUsize,
    /// How many times it read a whole app.
    pub verified: AtomicUsize,
    /// What opens when this program is gone.
    pub opens: Mutex<Vec<PathBuf>>,
    pub cannot_open: AtomicBool,
}

#[derive(Default)]
struct Time {
    left: Duration,
    slept: Duration,
    /// Somebody waits for more of it.
    is_over: bool,
}

impl TestMac {
    /// In the middle of what somebody waits for.
    pub fn sleep(&self, time: Duration) {
        self.time.lock().unwrap().slept += time;
    }

    /// From now on. What anybody does meanwhile takes none of it.
    pub fn give(&self, time: Duration) {
        let mut clock = self.time.lock().unwrap();
        (clock.left, clock.is_over) = (time, false);
    }

    /// What it tells within that time, in words, and each time that changes.
    pub async fn told(&self, news: &mut LocalBoxStream<'static, Update>, within: Duration) -> Vec<String> {
        self.give(within);
        let in_time = poll_fn(|cx| match news.poll_next_unpin(cx) {
            Poll::Pending if self.time.lock().unwrap().is_over => Poll::Ready(None),
            news => news,
        });
        let words = |update| match update {
            Update::UpToDate => "up to date".to_owned(),
            Update::Coming(release) => format!("{} comes", release.version),
            Update::Out(release) => format!("{} is out at {}", release.version, release.page.path()),
            Update::NoAnswer => "no answer".to_owned(),
        };
        let mut all: Vec<_> = in_time.map(words).collect().await;
        all.dedup();
        all
    }
}

impl Mac for TestMac {
    fn wait(&self, time: Duration) -> LocalBoxFuture<'static, Duration> {
        let clock = self.time.clone();
        let mut waits = time;
        let wait = future::poll_fn(move |_| {
            let mut clock = clock.lock().unwrap();
            let passed = waits.min(clock.left);
            clock.left -= passed;
            waits -= passed;
            clock.is_over = !waits.is_zero();
            if clock.is_over {
                return Poll::Pending;
            }
            Poll::Ready(time + std::mem::take(&mut clock.slept))
        });
        wait.boxed_local()
    }

    fn signer(&self, _app: &Path) -> Option<Signer> {
        self.signer_read.fetch_add(1, Relaxed);
        self.signer.lock().unwrap().clone()
    }

    fn verify(&self, app: &Path, signer: &Signer) -> Result<(), String> {
        self.verified.fetch_add(1, Relaxed);
        ThisMac.verify(app, signer)
    }

    fn open_later(&self, app: &Path, _note: &Path) -> io::Result<()> {
        if self.cannot_open.load(Relaxed) {
            return Err(io::Error::other("no shell"));
        }
        self.opens.lock().unwrap().push(app.into());
        Ok(())
    }
}

/// An app to be, before it is signed.
pub struct Tiny<'a> {
    pub name: &'a str,
    pub id: &'a str,
    pub version: &'a str,
    pub needs: &'a str,
}

pub fn tiny(version: &str) -> Tiny<'_> {
    Tiny {
        name: "Tiny.app",
        id: OURS,
        version,
        needs: "14.0",
    }
}

impl Tiny<'_> {
    /// Signed. What it calls itself is all that it asks of its next version.
    pub fn build(&self, folder: &Path) -> PathBuf {
        let app = folder.join(self.name);
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::copy("/usr/bin/true", app.join("Contents/MacOS/Tiny")).unwrap();
        fs::write(app.join("Contents/Info.plist"), self.facts()).unwrap();
        let requirement = format!("-r=designated => identifier \"{}\"", self.id);
        run("/usr/bin/codesign", &["-f", "-s", "-", &requirement], &[&app]);
        app
    }

    fn facts(&self) -> String {
        let Tiny { id, version, needs, .. } = self;
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleExecutable</key><string>Tiny</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>LSMinimumSystemVersion</key><string>{needs}</string>
</dict></plist>
"#
        )
    }
}

pub fn run(tool: &str, with: &[&str], paths: &[&Path]) {
    let done = Command::new(tool)
        .args(with)
        .args(paths)
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(done.success(), "{tool} {with:?} {paths:?}");
}

/// As `release.sh` makes it. `change`: what somebody does to the app after it
/// was signed.
pub fn zip(app: &Tiny, change: impl FnOnce(&Path)) -> Vec<u8> {
    let folder = tempfile::tempdir().unwrap();
    let built = app.build(folder.path());
    change(&built);
    let zip = folder.path().join("app.zip");
    run("/usr/bin/ditto", &["-c", "-k", "--keepParent"], &[&built, &zip]);
    fs::read(zip).unwrap()
}

/// GitHub's answer to who asks for the latest release.
pub fn latest(version: &str) -> Answer {
    Answer::status(302, "").header("location", &format!("{REPOSITORY}/releases/tag/v{version}"))
}

/// The two answers to who gets its file.
pub fn file(zip: Vec<u8>) -> [Answer; 2] {
    let kept = Answer::status(302, "").header("location", "/kept/here?signature=1");
    [kept, Answer::ok(zip)]
}

/// What was asked, without what every address begins with.
pub fn asked(server: &StubServer) -> Vec<String> {
    let start = format!("{REPOSITORY}/releases/");
    let requests = server.requests().into_iter();
    requests.map(|request| request.path.replace(&start, "")).collect()
}

impl World {
    /// Version 1.0.0 runs.
    pub fn new() -> World {
        // Whatever calls itself so is one of ours.
        let mac = TestMac {
            signer: Mutex::new(Some(Signer::named(OURS))),
            ..TestMac::default()
        };
        let world = World {
            home: tempfile::tempdir().unwrap(),
            mac: Arc::new(mac),
        };
        tiny("1.0.0").build(world.app().parent().unwrap());
        world
    }

    /// The app that runs.
    pub fn app(&self) -> PathBuf {
        self.home.path().join("Applications/Tiny.app")
    }

    /// Where the newer one waits, and the old one after that.
    pub fn other(&self) -> PathBuf {
        self.folder().join("other/Tiny.app")
    }

    pub fn folder(&self) -> PathBuf {
        self.home.path().join("updates")
    }

    pub fn updater(&self, server: &StubServer) -> Updater {
        self.updater_of("1.0.0", server)
    }

    /// Of an app with that version.
    pub fn updater_of(&self, version: &str, server: &StubServer) -> Updater {
        Updater::with(Setting {
            app: self.app(),
            ours: Version::read(version).unwrap(),
            folder: self.folder(),
            releases: Releases::of(&server.url(REPOSITORY)),
            mac: self.mac.clone(),
        })
    }
}

/// `None`: there is no app.
pub fn version_of(app: &Path) -> Option<String> {
    let list = fs::read_to_string(app.join("Contents/Info.plist")).ok()?;
    let (_, rest) = list.split_once("<key>CFBundleShortVersionString</key><string>")?;
    Some(rest.split_once('<')?.0.to_owned())
}
