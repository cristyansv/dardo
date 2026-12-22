//! Lets a copy of the app take the latest release from GitHub, as it would by
//! itself, and opens nothing: `take /somewhere/Freefall.app`. A release is good
//! when whoever has the one before gets it.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    let app = std::env::args().nth(1).expect("take APP");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build_local(tokio::runtime::LocalOptions::default());
    runtime.unwrap().block_on(mac::take(app.into()));
}

#[cfg(target_os = "macos")]
mod mac {
    use std::io;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::Arc;
    use std::time::Duration;

    use freefall_update::{Mac, Releases, Setting, Signer, ThisMac, Update, Updater, Updates, Version};
    use futures_util::future::LocalBoxFuture;
    use futures_util::{FutureExt, StreamExt};

    /// The real one, in a hurry, and the app stays closed.
    struct Closed;

    impl Mac for Closed {
        fn wait(&self, time: Duration) -> LocalBoxFuture<'static, Duration> {
            tokio::time::sleep(time / 100).map(move |()| time).boxed_local()
        }

        fn signer(&self, app: &Path) -> Option<Signer> {
            ThisMac.signer(app)
        }

        fn verify(&self, app: &Path, signer: &Signer) -> Result<(), String> {
            ThisMac.verify(app, signer)
        }

        fn open_later(&self, _app: &Path, _note: &Path) -> io::Result<()> {
            Ok(())
        }
    }

    pub async fn take(app: PathBuf) {
        let app = app.canonicalize().expect("an app");
        let had = ThisMac.signer(&app).expect("a signature");
        println!(
            "{} is there, known to Apple: {}",
            version(&app),
            had.is_known_to_apple()
        );
        let updater = Updater::with(Setting {
            ours: Version::read(&version(&app)).expect("a version"),
            folder: app.with_extension("updates"),
            releases: Releases::of_this_app(),
            mac: Arc::new(Closed),
            app: app.clone(),
        });
        let mut news = updater.news();
        while let Some(update) = news.next().await {
            println!("{update:?}");
            let is_coming = matches!(update, Update::Coming(_));
            if !is_coming || updater.install().await {
                break;
            }
        }
        ThisMac
            .verify(&app, &had)
            .expect("signed by whoever signed the one before");
        println!("{} is there now", version(&app));
    }

    fn version(app: &Path) -> String {
        let read = ["-extract", "CFBundleShortVersionString", "raw", "-o", "-"];
        let list = app.join("Contents/Info.plist");
        let said = Command::new("/usr/bin/plutil").args(read).arg(list).output().unwrap();
        String::from_utf8(said.stdout).unwrap().trim().to_owned()
    }
}
