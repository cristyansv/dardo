//! The internet goes and comes back.

use freefall_kernel::online::OFFLINE;

use super::*;

/// Whether the companion and the icon in the menu bar show that there is none.
fn shows(world: &World) -> (bool, bool) {
    (world.scene().is_offline, world.view().status() == Status::Offline)
}

/// The microphone gives sound all the time.
async fn after(world: &World, ms: u64) {
    for _ in 0..ms / 100 {
        sleep(Duration::from_millis(100)).await;
        world.speak(&[1]).await;
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_shows_once_that_is_sure_and_goes_at_once() {
    let world = World::hearing().await;
    world.internet(false).await;
    after(&world, 1900).await;
    assert_eq!(shows(&world), (false, false));
    after(&world, 200).await;
    assert_eq!((shows(&world), &*world.scene().pill), ((true, true), OFFLINE[0]));
    world.internet(false).await;
    after(&world, 60_000).await;
    assert_eq!(shows(&world), (true, true));
    world.internet(true).await;
    assert_eq!((shows(&world), &*world.scene().pill), ((false, false), "Listening"));
    assert_eq!(world.view().status(), Status::Listening);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn another_network_is_not_worth_a_word() {
    let world = World::hearing().await;
    for _ in 0..3 {
        world.internet(false).await;
        after(&world, 1500).await;
        assert_eq!(shows(&world), (false, false));
        world.internet(true).await;
        after(&world, 100).await;
    }
    after(&world, 10_000).await;
    assert_eq!(shows(&world), (false, false));
}

/// It waits with what they ask for, and does not wait for a moment more.
#[tokio::test(flavor = "local", start_paused = true)]
async fn the_brain_knows_it_at_once() {
    let world = World::hearing().await;
    let online = world.brains.started()[0].online.clone();
    for is_there in [false, true] {
        world.internet(is_there).await;
        assert_eq!(online.is(), is_there);
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_knows_that_too_when_it_starts() {
    let mut world = World::live();
    world.mac.online(false);
    world.start();
    sleep(Duration::from_millis(2100)).await;
    settle().await;
    assert_eq!(shows(&world), (true, true));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_goes_on_without_internet_shows_as_ever() {
    let world = World::hearing().await;
    world.internet(false).await;
    after(&world, 2100).await;
    for (label, status, pill) in [
        ("Thinking", Status::Offline, OFFLINE[0]),
        ("Working", Status::Working, "Working"),
        ("Listening", Status::Offline, OFFLINE[0]),
    ] {
        world.label(label).await;
        assert_eq!((world.view().status(), &*world.scene().pill), (status, pill));
        assert!(world.scene().is_offline, "{label}: the sign stays beside it");
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn muted_it_is_muted_and_has_the_sign_beside_it() {
    let world = World::hearing().await;
    world.internet(false).await;
    after(&world, 2100).await;
    world.wish(Wish::Live(false)).await;
    assert_eq!((world.view().status(), &*world.scene().pill), (Status::Ready, ""));
    assert!(world.scene().is_offline);
    world.wish(Wish::Live(true)).await;
    assert_eq!(shows(&world), (true, true));
}

#[tokio::test(flavor = "local")]
async fn nobody_watches_it_once_the_app_has_ended() {
    let mut world = World::ready().await;
    assert!(world.mac.is_watched());
    let Running { wishes, app, .. } = world.running.take().unwrap();
    drop(wishes);
    app.await;
    assert!(!world.mac.is_watched());
}
