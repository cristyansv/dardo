//! It keeps itself up to date.

use std::process;

use freefall_system::Window;
use freefall_update::testing::release;
use freefall_update::{Update, Version};

use super::*;

const SCREEN: Rect = Rect::new(0.0, 0.0, 400.0, 200.0);

/// A session is open, a newer version is here, and nobody did anything for a
/// minute. The app hears of that version with the next [`tick`].
async fn quiet() -> World {
    let world = World::ready().await;
    world.updates.is_here.set(true);
    sleep(Duration::from_secs(60)).await;
    world
}

/// What the app hears every few seconds. The answer is how many times it
/// wanted the newer version in its place since the last one.
async fn tick(world: &World) -> usize {
    let before = world.updates.installs.get();
    world.updates.tell(Update::Coming(release("1.2.3")));
    settle().await;
    world.updates.installs.get() - before
}

/// One of the app's own windows, on this level.
fn open(world: &World, layer: i64, height: f64) {
    world.mac.desk.show(Window {
        id: 7,
        pid: process::id() as i32,
        owner: String::new(),
        layer,
        area: Rect { h: height, ..SCREEN },
        alpha: 1.0,
    });
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_says_once_that_it_is_a_newer_version() {
    let mut world = World::new();
    world.updates.arrived.set(Version::read("1.2.3"));
    world.start();
    settle().await;
    assert_eq!(world.scene().bubble.as_deref(), Some("Updated to 1.2.3"));
    assert_eq!(world.updates.arrived.get(), None);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn github_is_asked_once_the_user_agreed_and_when_they_want_it() {
    let mut world = World::new();
    world.settings.agreed = None;
    world.start();
    world.until(|view| view.asks).await;
    assert!(!world.updates.is_looking());
    world.wish(Wish::Agree(true)).await;
    assert!(world.updates.is_looking());

    // Their file is read again with another model.
    world.updates.tell(Update::UpToDate);
    world.until(|view| view.update.is_some()).await;
    world.set("updates = false");
    world.change(|settings| settings.model = Some(GEMINI.into())).await;
    world.until(|view| view.model == GEMINI).await;
    assert_eq!((world.updates.is_looking(), world.view().update), (false, None));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_view_has_what_is_known() {
    let world = World::ready().await;
    assert_eq!(world.view().update, None);
    let all = [
        Update::NoAnswer,
        Update::UpToDate,
        Update::Out(release("1.2.3")),
        Update::Coming(release("1.2.4")),
    ];
    for update in all {
        world.updates.tell(update.clone());
        settle().await;
        assert_eq!(world.view().update, Some(update));
    }
    assert_eq!(world.view().problem, None);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_newer_version_begins_when_nobody_would_notice() {
    let mut world = World::ready().await;
    world.updates.is_here.set(true);
    sleep(Duration::from_secs(59)).await;
    assert_eq!(tick(&world).await, 0, "it has just begun");
    sleep(Duration::from_secs(1)).await;
    assert_eq!(tick(&world).await, 1);
    let app = world.running.take().unwrap().app;
    timeout(Duration::from_secs(8), app).await.expect("it makes room");
    assert!(world.mac.looks_at().is_none());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_app_goes_on_until_the_newer_one_has_its_place() {
    let world = quiet().await;
    world.updates.is_here.set(false);
    assert_eq!((tick(&world).await, tick(&world).await), (1, 1), "it is tried again");
    world.wish(Wish::Ask("open Notes".into())).await;
    assert!(world.brain().heard().iter().any(asked("open Notes")));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_while_somebody_does_something() {
    let world = quiet().await;
    world.task(1, "active", "Open Notes").await;
    sleep(Duration::from_secs(600)).await;
    assert_eq!(tick(&world).await, 0, "a task goes on");
    world.task(1, "done", "Open Notes").await;
    sleep(Duration::from_secs(59)).await;
    assert_eq!(tick(&world).await, 0, "they read what came of it");
    world.wish(Wish::SeeModels).await;
    sleep(Duration::from_secs(59)).await;
    assert_eq!(tick(&world).await, 0, "they looked at something");
    world.label("Thinking").await;
    sleep(Duration::from_secs(600)).await;
    assert_eq!(tick(&world).await, 0, "an answer is on its way");
    world.label("Listening").await;
    world.wish(Wish::Download(EAR.into())).await;
    sleep(Duration::from_secs(600)).await;
    assert_eq!(tick(&world).await, 0, "a model comes");
    world.wish(Wish::CancelDownload).await;
    world.wish(Wish::Talk(true)).await;
    for _ in 0..61 {
        sleep(Duration::from_secs(1)).await;
        world.speak(&[1]).await;
    }
    assert_eq!(tick(&world).await, 0, "they hold the talk keys");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_while_somebody_talks_in_live() {
    let world = World::hearing().await;
    world.updates.is_here.set(true);
    for said in ["I was", "I was thinking", "I was thinking about it"] {
        sleep(Duration::from_secs(59)).await;
        let heard = json!({"role": "user", "text": said, "final": false});
        world.say("live.transcript", heard).await;
    }
    assert_eq!(tick(&world).await, 0);
    sleep(Duration::from_secs(60)).await;
    assert_eq!(tick(&world).await, 1, "Live alone is nobody who talks");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_happens_by_itself_does_not_keep_it_waiting() {
    let world = quiet().await;
    world.see().await;
    world.mac.see(Seen::Held(Hold::PageUnknown));
    world.say("live.state", json!({"on": false})).await;
    assert_eq!(tick(&world).await, 1);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_while_a_window_of_its_own_is_open() {
    for (what, layer, height) in [
        ("the settings", 0, 200.0),
        ("the box of the icon", 25, 200.0),
        ("a menu", 101, 30.0),
        ("a drawing", 998, 200.0),
        ("an answer", 999, 200.0),
    ] {
        let world = quiet().await;
        open(&world, layer, height);
        assert_eq!(tick(&world).await, 0, "{what}");
    }
    let world = quiet().await;
    world.mac.desk.open_window(8, EDITOR, SCREEN);
    open(&world, 25, 30.0);
    open(&world, freefall_stage::COMPANION, 200.0);
    assert_eq!(tick(&world).await, 1, "these are always there");
}
