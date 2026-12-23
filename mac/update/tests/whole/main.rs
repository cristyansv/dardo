//! The whole way of a newer version, from a server on this Mac.
#![cfg(target_os = "macos")]

mod start;
mod world;

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use freefall_http::testing::{Answer, StubServer};
use freefall_update::{Mac, Signer, ThisMac, Update, Updater, Updates};
use futures_util::StreamExt;
use futures_util::future::join;
use futures_util::stream::LocalBoxStream;
use world::{Tiny, World, asked, file, latest, tiny, version_of, zip};

const FILE: &str = "download/v1.0.1/Freefall.zip";
const KEPT: &str = "/kept/here?signature=1";
const OUT: &str = "1.0.1 is out at /manurueda/dardo/releases/tag/v1.0.1";

fn minutes(count: u64) -> Duration {
    Duration::from_secs(60 * count)
}

#[tokio::test(flavor = "local")]
async fn a_newer_version_comes_once_and_waits() {
    let world = World::new();
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([latest("1.0.1"), kept, app, latest("1.0.1")]);
    let mut news = world.updater(&server).news();
    assert_eq!(world.mac.told(&mut news, minutes(1)).await, ["1.0.1 comes"]);
    assert_eq!(asked(&server), ["latest", FILE, KEPT]);
    let waits = world.other();
    assert_eq!(version_of(&waits).as_deref(), Some("1.0.1"));
    assert_eq!(version_of(&world.app()).as_deref(), Some("1.0.0"), "it only waits");
    // It says so again and again, and asks every two minutes.
    assert_eq!(world.mac.told(&mut news, minutes(2)).await, ["1.0.1 comes"]);
    assert_eq!(asked(&server), ["latest", FILE, KEPT, "latest"]);
    assert_eq!(world.mac.verified.load(Relaxed), 1, "and reads all of it once");
    assert_eq!(
        world.mac.signer_read.load(Relaxed),
        1,
        "nobody else signs an app that runs"
    );
    // The app starts again before it is in place.
    let server = StubServer::start([latest("1.0.1")]);
    let mut news = world.updater(&server).news();
    assert_eq!(world.mac.told(&mut news, minutes(1)).await, ["1.0.1 comes"]);
    assert_eq!(asked(&server), ["latest"], "it is there, and right");
}

#[tokio::test(flavor = "local")]
async fn what_waits_is_checked_again_when_the_app_starts() {
    let world = World::new();
    tiny("1.0.1").build(&world.folder().join("other"));
    fs::write(world.other().join("Contents/Info.plist"), "another").unwrap();
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([latest("1.0.1"), kept, app]);
    let mut news = world.updater(&server).news();
    assert_eq!(world.mac.told(&mut news, minutes(1)).await, ["1.0.1 comes"]);
    assert_eq!(asked(&server).len(), 3, "it came again");
    assert_eq!(version_of(&world.other()).as_deref(), Some("1.0.1"));
}

#[tokio::test(flavor = "local")]
async fn nothing_but_the_right_app_is_taken_and_it_is_asked_for_once() {
    let right = tiny("1.0.1");
    let add = |app: &Path| {
        fs::create_dir(app.join("Contents/Resources")).unwrap();
        fs::write(app.join("Contents/Resources/more"), "more").unwrap();
    };
    let edit = |app: &Path| fs::write(app.join("Contents/MacOS/Tiny"), "#!/bin/sh\n").unwrap();
    let of_another = Tiny {
        id: "org.example.other",
        ..tiny("1.0.1")
    };
    let too_new = Tiny {
        needs: "99.0",
        ..tiny("1.0.1")
    };
    let no_app = Tiny {
        name: "Tiny",
        ..tiny("1.0.1")
    };
    for (what, came) in [
        ("signed by another", zip(&of_another, |_| {})),
        ("another program in it", zip(&right, edit)),
        ("more in it than its author put there", zip(&right, add)),
        ("an old one as a new one", zip(&tiny("0.9.0"), |_| {})),
        ("not for this macOS", zip(&too_new, |_| {})),
        ("a folder that is no app", zip(&no_app, |_| {})),
        ("no zip", b"no zip".to_vec()),
    ] {
        let world = World::new();
        let [kept, app] = file(came);
        let server = StubServer::start([latest("1.0.1"), kept, app, latest("1.0.1")]);
        let mut news = world.updater(&server).news();
        let told = world.mac.told(&mut news, minutes(3)).await;
        assert_eq!(told, ["1.0.1 comes", "up to date"], "{what}");
        assert_eq!(asked(&server), ["latest", FILE, KEPT, "latest"], "{what}");
        let left: Vec<_> = fs::read_dir(world.folder()).unwrap().collect();
        assert_eq!(left.len(), 1, "{what}: only that it is skipped, in {left:?}");
    }
}

#[tokio::test(flavor = "local")]
async fn where_apple_has_checked_the_app_no_other_takes_its_place() {
    let world = World::new();
    let from_apple = r#"designated => identifier "org.example.tiny" and anchor apple generic"#;
    *world.mac.signer.lock().unwrap() = Signer::read(from_apple);
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([latest("1.0.1"), kept, app]);
    let mut news = world.updater(&server).news();
    let told = world.mac.told(&mut news, minutes(1)).await;
    assert_eq!(told, ["1.0.1 comes", "up to date"]);
    let checked = "download/v1.0.1/Freefall-for-Mac.zip";
    assert_eq!(asked(&server), ["latest", checked, KEPT]);
}

#[tokio::test(flavor = "local")]
async fn only_a_newer_version_is_fetched() {
    for version in ["1.0.0", "0.9.9"] {
        let world = World::new();
        let server = StubServer::start([latest(version), latest(version)]);
        let mut news = world.updater(&server).news();
        assert_eq!(world.mac.told(&mut news, minutes(3)).await, ["up to date"]);
        assert_eq!(asked(&server), ["latest", "latest"], "{version}");
        assert!(!world.folder().exists());
    }
}

#[tokio::test(flavor = "local")]
async fn a_version_that_was_taken_back_does_not_come() {
    let world = World::new();
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([latest("1.0.1"), kept, app, latest("1.0.0")]);
    let updater = world.updater(&server);
    let mut news = updater.news();
    let told = world.mac.told(&mut news, minutes(3)).await;
    assert_eq!(told, ["1.0.1 comes", "up to date"]);
    assert!(!updater.install().await);
}

#[tokio::test(flavor = "local")]
async fn it_looks_at_once_for_whoever_wants_to_know() {
    let world = World::new();
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([latest("1.0.0"), latest("1.0.1"), kept, app, latest("1.0.1")]);
    let updater = world.updater(&server);
    let mut news = updater.news();
    assert_eq!(world.mac.told(&mut news, minutes(1)).await, ["up to date"]);
    updater.look_now();
    let told = world.mac.told(&mut news, Duration::ZERO).await;
    assert_eq!(told, ["1.0.1 comes"], "nothing else is told while it looks");
    assert_eq!(asked(&server), ["latest", "latest", FILE, KEPT]);
    for _ in 0..4 {
        updater.look_now();
        world.mac.told(&mut news, Duration::from_secs(5)).await;
    }
    assert_eq!(asked(&server).len(), 4, "it had just looked");
    updater.look_now();
    assert_eq!(world.mac.told(&mut news, Duration::ZERO).await, ["1.0.1 comes"]);
    assert_eq!(asked(&server).len(), 5, "who looks again and again does not put it off");
}

#[tokio::test(flavor = "local")]
async fn an_app_that_nobody_signed_asks_nobody() {
    let world = World::new();
    assert_eq!(ThisMac.signer(&world.app()), None, "as macOS says");
    world.mac.signer.lock().unwrap().take();
    let server = StubServer::start([latest("1.0.1")]);
    let mut news = world.updater(&server).news();
    assert_eq!(world.mac.told(&mut news, minutes(30)).await, [""; 0]);
    assert!(asked(&server).is_empty());
}

#[tokio::test(flavor = "local")]
async fn it_looks_again_when_nobody_answered_and_after_the_mac_wakes() {
    let world = World::new();
    let gone = || Answer::status(503, "later");
    let server = StubServer::start([gone(), latest("1.0.0"), gone()]);
    let mut news = world.updater(&server).news();
    assert_eq!(world.mac.told(&mut news, minutes(2)).await, ["no answer"]);
    assert_eq!(asked(&server).len(), 1);
    world.mac.sleep(minutes(5));
    let told = world.mac.told(&mut news, minutes(1)).await;
    assert_eq!(told, ["no answer", "up to date"], "it did not wait for two minutes");
    let told = world.mac.told(&mut news, minutes(2)).await;
    assert_eq!(told, ["up to date", "no answer"]);
    assert_eq!(asked(&server).len(), 3);
}

#[tokio::test(flavor = "local")]
async fn a_version_that_is_here_comes_also_without_a_network() {
    let world = World::new();
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([latest("1.0.1"), kept, app, Answer::status(503, "later")]);
    let updater = world.updater(&server);
    let mut news = updater.news();
    assert_eq!(world.mac.told(&mut news, minutes(3)).await, ["1.0.1 comes"]);
    assert_eq!(asked(&server).len(), 4);
    assert!(updater.install().await);
}

#[tokio::test(flavor = "local")]
async fn a_file_that_does_not_come_is_asked_for_again() {
    let world = World::new();
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([
        latest("1.0.1"),
        Answer::status(503, "later"),
        latest("1.0.1"),
        kept,
        app,
    ]);
    let mut news = world.updater(&server).news();
    let told = world.mac.told(&mut news, minutes(3)).await;
    assert_eq!(told, ["1.0.1 comes", "no answer", "1.0.1 comes"]);
    assert_eq!(asked(&server), ["latest", FILE, "latest", FILE, KEPT]);
}

// ---------------------------------------------------- it takes the place

/// Version 1.0.1 waits, and this is who found it.
async fn ready(world: &World) -> (Updater, LocalBoxStream<'static, Update>) {
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([latest("1.0.1"), kept, app, latest("1.0.1")]);
    let updater = world.updater(&server);
    let mut news = updater.news();
    assert_eq!(world.mac.told(&mut news, minutes(1)).await, ["1.0.1 comes"]);
    (updater, news)
}

#[tokio::test(flavor = "local")]
async fn it_takes_the_place_of_the_old_one_and_opens_when_that_is_gone() {
    let world = World::new();
    let (updater, _news) = ready(&world).await;
    assert_eq!(updater.arrived(), None);
    let (first, second) = join(updater.install(), updater.install()).await;
    assert!(first && !second, "it happens once");
    assert_eq!(version_of(&world.app()).as_deref(), Some("1.0.1"));
    assert_eq!(version_of(&world.other()).as_deref(), Some("1.0.0"), "until it starts");
    assert_eq!(*world.mac.opens.lock().unwrap(), [world.app()]);
    // It starts.
    let newer = world.updater_of("1.0.1", &StubServer::start([]));
    assert_eq!(
        newer.arrived().map(|version| version.to_string()).as_deref(),
        Some("1.0.1")
    );
    assert_eq!(newer.arrived(), None, "it says so once");
    let left = fs::read_dir(world.folder()).unwrap().count();
    assert_eq!(left, 0, "nothing of the old one stays");
}

#[tokio::test(flavor = "local")]
async fn what_waits_is_checked_again_before_it_takes_the_place() {
    let world = World::new();
    let (updater, mut news) = ready(&world).await;
    fs::write(world.other().join("Contents/MacOS/Tiny"), "#!/bin/sh\n").unwrap();
    assert!(!updater.install().await);
    assert_eq!(version_of(&world.app()).as_deref(), Some("1.0.0"));
    assert!(world.mac.opens.lock().unwrap().is_empty() && !world.other().exists());
    let told = world.mac.told(&mut news, minutes(1)).await;
    assert_eq!(told, [""; 0], "it has to come again");
}

#[tokio::test(flavor = "local")]
async fn what_waits_stays_out_once_there_is_a_newer_one() {
    let world = World::new();
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([latest("1.0.1"), kept, app, latest("1.0.2")]);
    let updater = world.updater(&server);
    let mut news = updater.news();
    assert_eq!(world.mac.told(&mut news, minutes(2)).await, ["1.0.1 comes"]);
    world.mac.give(minutes(1));
    let is_newer = |update: &Update| update.release().unwrap().version.to_string() == "1.0.2";
    while !is_newer(&news.next().await.unwrap()) {}
    assert!(!updater.install().await, "the newer one is still on its way");
    assert_eq!(version_of(&world.app()).as_deref(), Some("1.0.0"));
}

#[tokio::test(flavor = "local")]
async fn when_nobody_can_open_the_newer_one_the_old_one_stays() {
    let world = World::new();
    let (updater, mut news) = ready(&world).await;
    world.mac.cannot_open.store(true, Relaxed);
    assert!(!updater.install().await);
    assert_eq!(version_of(&world.app()).as_deref(), Some("1.0.0"));
    // Also when it asks again: it would only fail again.
    assert_eq!(world.mac.told(&mut news, minutes(15)).await, [OUT]);
    // The next time it starts it knows of no change.
    assert_eq!(world.updater(&StubServer::start([])).arrived(), None);
}

#[tokio::test(flavor = "local")]
async fn where_the_app_may_not_write_the_user_has_to_get_it() {
    let world = World::new();
    let applications = world.app().parent().unwrap().to_owned();
    fs::set_permissions(&applications, Permissions::from_mode(0o500)).unwrap();
    let server = StubServer::start([latest("1.0.1"), Answer::status(503, "later")]);
    let updater = world.updater(&server);
    let mut news = updater.news();
    assert_eq!(world.mac.told(&mut news, minutes(1)).await, [OUT]);
    assert!(!updater.install().await);
    assert_eq!(world.mac.told(&mut news, minutes(2)).await, [OUT]);
    assert_eq!(asked(&server), ["latest", "latest"], "it does not come for nothing");
    fs::set_permissions(&applications, Permissions::from_mode(0o700)).unwrap();
}
