//! An app on this Mac brings itself up to date: macOS opens it, it gets its
//! next version from a server here, takes its own place and opens again. It
//! has no window and no icon.
//!
//! `FREEFALL_MAC=1 cargo test -p freefall-update --test mac`

#[cfg(not(target_os = "macos"))]
fn main() {}

/// The app is this program too.
#[cfg(target_os = "macos")]
fn main() {
    let program = std::env::current_exe().unwrap();
    match program
        .ancestors()
        .find(|path| path.extension().is_some_and(|end| end == "app"))
    {
        Some(app) => app::run(app),
        None => freefall_system::testing::on_this_mac("it opens an app of its own, twice", test::it_opens_again),
    }
}

/// What the app and its test know: the folder of both has a file with the
/// server, and one where the app writes what it does.
#[cfg(target_os = "macos")]
mod app {
    use std::fs::OpenOptions;
    use std::io::{self, Write};
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;
    use std::{fs, process, thread};

    use freefall_system::testing::app_behind;
    use freefall_update::{Mac, News, Releases, Setting, Signer, ThisMac, Updater, Updates, Version};
    use futures_util::future::LocalBoxFuture;
    use futures_util::{FutureExt, StreamExt};
    use objc2::MainThreadMarker;
    use tokio::runtime::LocalOptions;
    use url::Url;

    pub const ID: &str = "org.example.tiny-update";

    /// The real one, but that it is in a hurry and that nobody signed the app.
    struct Hurried;

    impl Mac for Hurried {
        fn wait(&self, time: Duration) -> LocalBoxFuture<'static, Duration> {
            tokio::time::sleep(time / 100).map(move |()| time).boxed_local()
        }

        fn signer(&self, _app: &Path) -> Option<Signer> {
            Some(Signer::named(ID))
        }

        fn verify(&self, app: &Path, signer: &Signer) -> Result<(), String> {
            ThisMac.verify(app, signer)
        }

        fn open_later(&self, app: &Path, note: &Path) -> io::Result<()> {
            ThisMac.open_later(app, note)
        }

        fn show(&self, _page: &Url) {}
    }

    pub fn run(app: &Path) -> ! {
        let program = app_behind(MainThreadMarker::new().unwrap());
        let app = app.to_owned();
        thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build_local(LocalOptions::default())
                .unwrap();
            runtime.block_on(live(&app));
            process::exit(0);
        });
        program.run();
        process::exit(1)
    }

    async fn live(app: &Path) {
        let home = app.parent().unwrap().parent().unwrap();
        let version = version(app);
        let say = |what: &str| {
            let mut log = OpenOptions::new()
                .create(true)
                .append(true)
                .open(home.join("log"))
                .unwrap();
            writeln!(log, "{version} {what}").unwrap();
        };
        let updater = Updater::with(Setting {
            app: app.to_owned(),
            ours: Version::read(&version).unwrap(),
            folder: home.join("updates"),
            releases: Releases::of(&fs::read_to_string(home.join("server")).unwrap()),
            mac: Arc::new(Hurried),
        });
        say("starts");
        if let Some(arrived) = updater.arrived() {
            return say(&format!("arrived, live {}", arrived.live));
        }
        match updater.news().next().await {
            Some(News::Ready(release)) => say(&format!("has {}", release.version)),
            other => return say(&format!("has {other:?}")),
        }
        match updater.install(true).await {
            true => say("goes"),
            false => say("stays"),
        }
    }

    pub fn version(app: &Path) -> String {
        let list = app.join("Contents/Info.plist");
        let mut plutil = process::Command::new("/usr/bin/plutil");
        let said = plutil
            .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
            .arg(list);
        String::from_utf8(said.output().unwrap().stdout)
            .unwrap()
            .trim()
            .to_owned()
    }
}

#[cfg(target_os = "macos")]
mod test {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::thread::sleep;
    use std::time::{Duration, Instant};
    use std::{env, fs};

    use freefall_http::testing::{Answer, StubServer};

    use crate::app::{ID, version};

    const REGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework\
                            /Support/lsregister";

    pub fn it_opens_again() {
        let home = tempfile::tempdir().unwrap();
        // macOS knows a folder by its real name.
        let home = home.path().canonicalize().unwrap();
        let (applications, newer) = (home.join("Applications"), home.join("newer"));
        let app = build(&applications, "1.0.0");
        let zip = home.join("app.zip");
        run(
            "/usr/bin/ditto",
            &["-c", "-k", "--keepParent"],
            &[&build(&newer, "1.0.1"), &zip],
        );
        let server = StubServer::start([
            Answer::status(302, "").header("location", "/manurueda/dardo/releases/tag/v1.0.1"),
            Answer::ok(fs::read(zip).unwrap()),
        ]);
        fs::write(home.join("server"), server.url("/manurueda/dardo")).unwrap();
        run("/usr/bin/open", &["-g"], &[&app]);
        let log = || fs::read_to_string(home.join("log")).unwrap_or_default();
        let start = Instant::now();
        while !log().contains("arrived") && start.elapsed() < Duration::from_secs(40) {
            sleep(Duration::from_millis(50));
        }
        let left: Vec<_> = fs::read_dir(home.join("updates")).unwrap().collect();
        for folder in [&app, &newer.join("Tiny.app")] {
            let _ = Command::new(REGISTER).arg("-u").arg(folder).output();
        }
        let did = "1.0.0 starts\n1.0.0 has 1.0.1\n1.0.0 goes\n1.0.1 starts\n1.0.1 arrived, live true\n";
        assert_eq!(log(), did);
        assert_eq!(version(&app), "1.0.1");
        assert!(left.is_empty(), "{left:?}");
        println!("it opened again, up to date, after {:?}", start.elapsed());
    }

    fn build(folder: &Path, version: &str) -> PathBuf {
        let app = folder.join("Tiny.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::copy(env::current_exe().unwrap(), app.join("Contents/MacOS/Tiny")).unwrap();
        let facts = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{ID}</string>
<key>CFBundleExecutable</key><string>Tiny</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>LSMinimumSystemVersion</key><string>14.0</string>
<key>LSUIElement</key><true/>
</dict></plist>
"#
        );
        fs::write(app.join("Contents/Info.plist"), facts).unwrap();
        let requirement = format!("-r=designated => identifier \"{ID}\"");
        run("/usr/bin/codesign", &["-f", "-s", "-", &requirement], &[&app]);
        app
    }

    fn run(tool: &str, with: &[&str], paths: &[&Path]) {
        let done = Command::new(tool).args(with).args(paths).output().unwrap();
        assert!(
            done.status.success(),
            "{tool}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
    }
}
