//! All of it together: looks, gets what is newer, and checks it.

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use async_stream::stream;
use freefall_kernel::job::off_thread;
use futures_util::StreamExt;
use futures_util::stream::LocalBoxStream;

use crate::folder::Folder;
use crate::github::{Failed, GitHub};
use crate::package::{facts, fits, macos, only_app, unpack};
use crate::release::{Release, Releases};
use crate::rhythm::{Rhythm, TICK};
use crate::signer::Signer;
use crate::this_mac::{Mac, ThisMac};
use crate::version::Version;
use crate::{News, Updates};

/// The real one.
pub struct Updater(Rc<Parts>);

/// What it works with, which a test chooses.
pub struct Setting {
    /// The app that runs, and its version.
    pub app: PathBuf,
    pub ours: Version,
    /// Where a newer one waits.
    pub folder: PathBuf,
    pub releases: Releases,
    pub mac: Arc<dyn Mac>,
}

struct Parts {
    app: PathBuf,
    ours: Version,
    folder: Folder,
    releases: Releases,
    mac: Arc<dyn Mac>,
    /// What there is to tell now.
    found: RefCell<Option<News>>,
}

impl Updater {
    /// `app`: the one that runs. `folder`: its own, for what comes.
    pub fn new(app: PathBuf, folder: PathBuf) -> Updater {
        Updater::with(Setting {
            app,
            ours: Version::read(env!("CARGO_PKG_VERSION")).expect("three numbers"),
            folder,
            releases: Releases::of_this_app(),
            mac: Arc::new(ThisMac),
        })
    }

    pub fn with(setting: Setting) -> Updater {
        Updater(Rc::new(Parts {
            app: setting.app,
            ours: setting.ours,
            folder: Folder::new(setting.folder),
            releases: setting.releases,
            mac: setting.mac,
            found: RefCell::default(),
        }))
    }
}

impl Updates for Updater {
    fn news(&self) -> LocalBoxStream<'static, News> {
        let parts = self.0.clone();
        let news = stream! {
            // Only an app that says whose it is can tell who made another.
            let Some(signer) = parts.signer().await else { return };
            let mut rhythm = Rhythm::new();
            loop {
                let passed = parts.mac.wait(TICK).await;
                if rhythm.is_time(passed) {
                    parts.look(&signer).await;
                }
                let found = parts.found.borrow().clone();
                if let Some(news) = found {
                    yield news;
                }
            }
        };
        news.boxed_local()
    }
}

impl Parts {
    async fn signer(&self) -> Option<Signer> {
        let (mac, app) = (self.mac.clone(), self.app.clone());
        off_thread(move || mac.signer(&app)).await
    }

    /// Whatever goes wrong, it says nothing of it, and looks again.
    async fn look(&self, signer: &Signer) {
        let github = GitHub::new(self.releases.clone());
        let Ok(latest) = github.latest().await else { return };
        let is_new = |release: &Release| release.version > self.ours && !self.folder.skips(release.version);
        let newer = latest.filter(is_new);
        let known = self.found.borrow().as_ref().map(|news| news.release().clone());
        if newer == known {
            return;
        }
        // The one that was found may have been taken back.
        self.found.take();
        let Some(release) = newer else { return };
        match self.have(&github, &release, signer).await {
            Ok(()) => {
                self.found.replace(Some(News::Ready(release)));
            }
            Err(Failed::ForNow) => {}
            Err(Failed::ForGood(why)) => {
                let _ = self.folder.skip(release.version, &why);
            }
        }
    }

    /// It waits in its folder after that, and is right.
    async fn have(&self, github: &GitHub, release: &Release, signer: &Signer) -> Result<(), Failed> {
        let check = Check {
            version: release.version,
            signer: signer.clone(),
            mac: self.mac.clone(),
        };
        let folder = self.folder.clone();
        let (next, this) = (folder.next(), check.clone());
        if off_thread(move || this.find(&next).is_ok()).await {
            // It came before the app started the last time.
            return Ok(());
        }
        let parts = folder.parts().map_err(for_now)?;
        let zip = parts.path().join("app.zip");
        github.get(release, &zip).await?;
        off_thread(move || {
            let ready = parts.path().join("ready");
            unpack(&zip, &ready).map_err(Failed::ForGood)?;
            fs::remove_file(&zip).map_err(for_now)?;
            check.find(&ready).map_err(Failed::ForGood)?;
            folder.wait(&ready).map_err(for_now)
        })
        .await
    }
}

fn for_now(_: io::Error) -> Failed {
    Failed::ForNow
}

/// What a newer version has to be.
#[derive(Clone)]
pub(crate) struct Check {
    version: Version,
    signer: Signer,
    mac: Arc<dyn Mac>,
}

impl Check {
    /// The app in that folder, if it is the right one. An error is what is
    /// wrong with it. It takes a moment: every byte of it is read.
    pub(crate) fn find(&self, folder: &Path) -> Result<PathBuf, String> {
        let app = only_app(folder)?;
        self.mac.verify(&app, &self.signer)?;
        // What it says of itself is worth something now.
        fits(&facts(&app)?, self.version, &macos()?)?;
        Ok(app)
    }
}
