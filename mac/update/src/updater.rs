//! All of it together: looks, gets what is newer, checks it, and puts it in
//! the place of this app.

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use async_stream::stream;
use freefall_kernel::job::off_thread;
use futures_util::future::LocalBoxFuture;
use futures_util::stream::LocalBoxStream;
use futures_util::{FutureExt, StreamExt};
use tokio::task::spawn_blocking;

use crate::change::{Change, Kept};
use crate::folder::Folder;
use crate::github::{Failed, GitHub};
use crate::package::{Check, unpack};
use crate::place::is_free;
use crate::release::{Release, Releases};
use crate::rhythm::{Rhythm, TICK};
use crate::signer::Signer;
use crate::this_mac::{Mac, ThisMac};
use crate::version::Version;
use crate::{Arrived, News, Updates};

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

    fn arrived(&self) -> Option<Arrived> {
        let Parts { folder, ours, .. } = &*self.0;
        let note = folder.take(*ours);
        folder.tidy();
        Some(Arrived {
            version: *ours,
            live: note?.live,
        })
    }

    fn install(&self, live: bool) -> LocalBoxFuture<'static, bool> {
        let parts = self.0.clone();
        async move { parts.install(live).await }.boxed_local()
    }

    fn show_page(&self) {
        let page = self.0.found.borrow().as_ref().map(|news| news.release().page.clone());
        let mac = self.0.mac.clone();
        if let Some(page) = page {
            spawn_blocking(move || mac.show(&page));
        }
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
        if self.folder.make().is_err() || !is_free(&self.app, self.folder.path()) {
            self.found.replace(Some(News::ByHand(release)));
            return;
        }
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
        let check = self.check(release, signer.clone());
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

    fn check(&self, release: &Release, signer: Signer) -> Check {
        Check {
            version: release.version,
            signer,
            mac: self.mac.clone(),
        }
    }

    async fn install(&self, live: bool) -> bool {
        let Some(News::Ready(release)) = self.found.take() else {
            return false;
        };
        let Some(signer) = self.signer().await else {
            return false;
        };
        let change = Change {
            app: self.app.clone(),
            folder: self.folder.clone(),
            check: self.check(&release, signer),
            mac: self.mac.clone(),
            live,
        };
        let done = off_thread(move || change.make()).await;
        if done == Err(Kept::NotOurs) {
            self.found.replace(Some(News::ByHand(release)));
        }
        done.is_ok()
    }
}

fn for_now(_: io::Error) -> Failed {
    Failed::ForNow
}
