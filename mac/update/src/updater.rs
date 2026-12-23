//! All of it together: looks, gets what is newer, checks it, and puts it in
//! the place of this app.

use std::cell::{OnceCell, RefCell};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use async_stream::stream;
use freefall_kernel::job::{off_thread, unless};
use futures_util::future::LocalBoxFuture;
use futures_util::stream::LocalBoxStream;
use futures_util::{FutureExt, StreamExt};
use tokio::sync::Notify;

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
use crate::{Update, Updates};

/// What this app looks for, and with what.
pub struct Setting {
    /// The one that runs.
    pub app: PathBuf,
    pub ours: Version,
    /// Its own, for what it gets. It is on the disk of the app, or the user
    /// has to do it.
    pub folder: PathBuf,
    pub releases: Releases,
    pub mac: Arc<dyn Mac>,
}

pub struct Updater(Rc<Parts>);

struct Parts {
    app: PathBuf,
    ours: Version,
    folder: Folder,
    releases: Releases,
    mac: Arc<dyn Mac>,
    /// Of this app, once somebody had to know.
    signer: OnceCell<Signer>,
    /// Since the last look. One that is coming is here already.
    known: RefCell<Option<Update>>,
    /// Somebody wants to know now.
    wanted: Notify,
}

impl Updater {
    /// Of the app that this is a part of.
    pub fn new(ours: Version, app: PathBuf, folder: PathBuf) -> Updater {
        Updater::with(Setting {
            app,
            ours,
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
            signer: OnceCell::new(),
            known: RefCell::default(),
            wanted: Notify::new(),
        }))
    }
}

impl Updates for Updater {
    fn arrived(&self) -> Option<Version> {
        let Parts { folder, ours, .. } = &*self.0;
        let is_new = folder.take(*ours);
        if is_new {
            // It is the old one by now.
            folder.drop_other();
        }
        folder.tidy();
        is_new.then_some(*ours)
    }

    fn news(&self) -> LocalBoxStream<'static, Update> {
        let parts = self.0.clone();
        let news = stream! {
            let mut rhythm = Rhythm::new();
            let mut tick = parts.mac.wait(TICK);
            loop {
                let is_time = match unless(parts.wanted.notified(), &mut tick).await {
                    Ok(passed) => rhythm.is_time(passed),
                    Err(()) if rhythm.is_wanted() => true,
                    // The tick goes on.
                    Err(()) => continue,
                };
                tick = parts.mac.wait(TICK);
                // What is known stays until there is an answer.
                if is_time && let Some(release) = parts.look().await {
                    yield Update::Coming(release.clone());
                    parts.fetch(release).await;
                }
                let known = parts.known.borrow().clone();
                if let Some(known) = known {
                    yield known;
                }
            }
        };
        news.boxed_local()
    }

    fn look_now(&self) {
        self.0.wanted.notify_one();
    }

    fn install(&self) -> LocalBoxFuture<'static, bool> {
        let parts = self.0.clone();
        async move { parts.install().await }.boxed_local()
    }
}

impl Parts {
    /// It stays the same for as long as the app runs, and to ask starts a
    /// program. Without an answer it is asked again.
    async fn signer(&self) -> Option<Signer> {
        if self.signer.get().is_none() {
            let (mac, app) = (self.mac.clone(), self.app.clone());
            let signer = off_thread(move || mac.signer(&app)).await?;
            let _ = self.signer.set(signer);
        }
        self.signer.get().cloned()
    }

    /// The answer is a newer version that is not here yet.
    async fn look(&self) -> Option<Release> {
        // Only an app that says whose it is can tell who made another.
        self.signer().await?;
        let latest = GitHub::new(self.releases.clone()).latest().await;
        let mut known = self.known.borrow_mut();
        let newer = known.as_ref().and_then(Update::release);
        let Ok(latest) = latest else {
            // What was newer still is.
            if newer.is_none() {
                *known = Some(Update::NoAnswer);
            }
            return None;
        };
        let is_new = |release: &Release| release.version > self.ours && !self.folder.skips(release.version);
        let Some(release) = latest.filter(is_new) else {
            *known = Some(Update::UpToDate);
            return None;
        };
        if newer == Some(&release) {
            return None;
        }
        if self.folder.make().is_err() || !is_free(&self.app, self.folder.path()) {
            *known = Some(Update::Out(release));
            return None;
        }
        // The one before may have been taken back.
        *known = None;
        Some(release)
    }

    async fn fetch(&self, release: Release) {
        let known = match self.have(&release).await {
            Ok(()) => Update::Coming(release),
            Err(Failed::ForNow) => Update::NoAnswer,
            Err(Failed::ForGood(why)) => {
                let _ = self.folder.skip(release.version, &why);
                Update::UpToDate
            }
        };
        self.known.replace(Some(known));
    }

    /// It waits in its folder after that, and is right.
    async fn have(&self, release: &Release) -> Result<(), Failed> {
        let check = self.check(release).await.ok_or(Failed::ForNow)?;
        let folder = self.folder.clone();
        let (other, this) = (folder.other(), check.clone());
        if off_thread(move || this.find(&other).is_ok()).await {
            // It came before the app started the last time.
            return Ok(());
        }
        let parts = folder.parts().map_err(for_now)?;
        let zip = parts.path().join("app.zip");
        let file = release.file(&check.signer);
        GitHub::new(self.releases.clone()).get(file, &zip).await?;
        off_thread(move || {
            let ready = parts.path().join("ready");
            unpack(&zip, &ready).map_err(Failed::ForGood)?;
            fs::remove_file(&zip).map_err(for_now)?;
            check.find(&ready).map_err(Failed::ForGood)?;
            folder.wait(&ready).map_err(for_now)
        })
        .await
    }

    async fn check(&self, release: &Release) -> Option<Check> {
        Some(Check {
            version: release.version,
            signer: self.signer().await?,
            mac: self.mac.clone(),
        })
    }

    async fn install(&self) -> bool {
        let known = self.known.take();
        let Some(Update::Coming(release)) = known else {
            self.known.replace(known);
            return false;
        };
        // Until it is done nobody hears of it, and nobody begins again.
        let Some(check) = self.check(&release).await else {
            return false;
        };
        let change = Change {
            app: self.app.clone(),
            folder: self.folder.clone(),
            check,
            mac: self.mac.clone(),
        };
        let kept = off_thread(move || change.make()).await.err();
        if kept == Some(Kept::NotOurs) {
            self.known.replace(Some(Update::Out(release)));
        }
        // What was wrong has to come again.
        kept.is_none()
    }
}

fn for_now(_: io::Error) -> Failed {
    Failed::ForNow
}
