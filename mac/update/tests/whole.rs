//! The whole way of a newer version, from a server on this Mac.
#![cfg(target_os = "macos")]

mod world;

use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use freefall_http::testing::{Answer, StubServer};
use freefall_update::{Mac, ThisMac, Updates};
use world::{Tiny, World, asked, file, latest, tiny, version_of, zip};

const FILE: &str = "download/v1.0.1/Freefall.zip";
const KEPT: &str = "/kept/here?signature=1";

fn minutes(count: u64) -> Duration {
    Duration::from_secs(60 * count)
}

#[tokio::test(flavor = "local")]
async fn a_newer_version_comes_once_and_waits() {
    let world = World::new();
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([latest("1.0.1"), kept, app, latest("1.0.1")]);
    let mut news = world.updater(&server).news();
    assert_eq!(world.mac.told(&mut news, minutes(1)).await.as_deref(), Some("1.0.1"));
    assert_eq!(asked(&server), ["latest", FILE, KEPT]);
    let waits = world.folder().join("next/Tiny.app");
    assert_eq!(version_of(&waits).as_deref(), Some("1.0.1"));
    assert_eq!(
        version_of(&world.app()).as_deref(),
        Some("1.0.0"),
        "nothing is in its place yet"
    );
    // It says so again and again, and asks every ten minutes.
    for _ in 0..61 {
        assert_eq!(world.mac.told(&mut news, minutes(1)).await.as_deref(), Some("1.0.1"));
    }
    assert_eq!(asked(&server), ["latest", FILE, KEPT, "latest"]);
    assert_eq!(world.mac.verified.load(Relaxed), 1, "and reads all of it once");
    // The app starts again before it is in place.
    let server = StubServer::start([latest("1.0.1")]);
    let mut news = world.updater(&server).news();
    assert_eq!(world.mac.told(&mut news, minutes(1)).await.as_deref(), Some("1.0.1"));
    assert_eq!(asked(&server), ["latest"], "it is there, and right");
}

#[tokio::test(flavor = "local")]
async fn what_waits_is_checked_again_before_anybody_hears_of_it() {
    let world = World::new();
    let waits = world.folder().join("next");
    let changed = tiny("1.0.1").build(&waits);
    fs::write(changed.join("Contents/Info.plist"), "another").unwrap();
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([latest("1.0.1"), kept, app]);
    let mut news = world.updater(&server).news();
    assert_eq!(world.mac.told(&mut news, minutes(1)).await.as_deref(), Some("1.0.1"));
    assert_eq!(asked(&server).len(), 3, "it came again");
    assert_eq!(version_of(&waits.join("Tiny.app")).as_deref(), Some("1.0.1"));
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
        assert_eq!(world.mac.told(&mut news, minutes(15)).await, None, "{what}");
        assert_eq!(asked(&server), ["latest", FILE, KEPT, "latest"], "{what}");
        let left: Vec<_> = fs::read_dir(world.folder()).unwrap().collect();
        assert_eq!(left.len(), 1, "{what}: only that it is skipped, in {left:?}");
    }
}

#[tokio::test(flavor = "local")]
async fn only_a_newer_version_is_fetched() {
    for version in ["1.0.0", "0.9.9"] {
        let world = World::new();
        let server = StubServer::start([latest(version), latest(version)]);
        let mut news = world.updater(&server).news();
        assert_eq!(world.mac.told(&mut news, minutes(11)).await, None);
        assert_eq!(asked(&server), ["latest", "latest"], "{version}");
        assert!(!world.folder().exists());
    }
}

#[tokio::test(flavor = "local")]
async fn a_version_that_was_taken_back_does_not_come() {
    let world = World::new();
    let [kept, app] = file(zip(&tiny("1.0.1"), |_| {}));
    let server = StubServer::start([latest("1.0.1"), kept, app, latest("1.0.0")]);
    let mut news = world.updater(&server).news();
    for _ in 0..60 {
        assert!(world.mac.told(&mut news, minutes(1)).await.is_some());
    }
    assert_eq!(world.mac.told(&mut news, minutes(5)).await, None);
}

#[tokio::test(flavor = "local")]
async fn an_app_that_nobody_signed_asks_nobody() {
    let world = World::new();
    assert_eq!(ThisMac.signer(&world.app()), None, "as macOS says");
    world.mac.knows_nobody();
    let server = StubServer::start([latest("1.0.1")]);
    let mut news = world.updater(&server).news();
    assert_eq!(world.mac.told(&mut news, minutes(30)).await, None);
    assert!(asked(&server).is_empty());
}

#[tokio::test(flavor = "local")]
async fn it_looks_again_after_the_mac_wakes_and_when_nobody_answered() {
    let world = World::new();
    let gone = Answer::status(503, "later");
    let server = StubServer::start([gone, latest("1.0.0"), latest("1.0.0")]);
    let mut news = world.updater(&server).news();
    assert_eq!(world.mac.told(&mut news, minutes(2)).await, None);
    assert_eq!(asked(&server).len(), 1);
    world.mac.sleep(minutes(5));
    assert_eq!(world.mac.told(&mut news, minutes(1)).await, None);
    assert_eq!(asked(&server).len(), 2, "it did not wait for ten minutes");
    assert_eq!(world.mac.told(&mut news, minutes(10)).await, None);
    assert_eq!(asked(&server).len(), 3);
}
