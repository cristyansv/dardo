//! It keeps itself up to date.

use std::process;

use freefall_system::Window;
use freefall_update::testing::release;
use freefall_update::{Update, Version};

use super::orders::over;
use super::*;
use crate::claude::Missing;

const SCREEN: Rect = Rect::new(0.0, 0.0, 400.0, 200.0);

/// So many seconds nobody wanted anything of it.
const QUIET: u32 = 5;

/// A session is open, a newer version is here, and nobody did anything for a
/// moment. The app hears of that version with the next [`tick`].
async fn quiet() -> World {
    let world = World::ready().await;
    world.updates.is_here.set(true);
    pass(&world, QUIET).await;
    world
}

/// The same, with Live.
async fn listening() -> World {
    let world = World::hearing().await;
    world.updates.is_here.set(true);
    pass(&world, QUIET).await;
    world
}

/// So many seconds go by. What is open hears the room.
async fn pass(world: &World, seconds: u32) {
    for _ in 0..seconds {
        sleep(Duration::from_secs(1)).await;
        if world.sound.is_open() {
            world.sound.speak(&[1]);
        }
    }
    settle().await;
}

/// What the app hears every few seconds. The answer is how many times it
/// wanted the newer version in its place since the last one.
async fn tick(world: &World) -> usize {
    let before = world.updates.installs.get();
    world.updates.tell(Update::Coming(release("1.2.3")));
    settle().await;
    world.updates.installs.get() - before
}

/// The same after so many seconds, without another tick.
async fn after(world: &World, seconds: u32) -> usize {
    let before = world.updates.installs.get();
    pass(world, seconds).await;
    world.updates.installs.get() - before
}

/// Somebody begins or ends to talk where Live hears it.
pub(super) async fn talks(world: &World, active: bool) {
    world
        .say("live.activity", json!({"who": "user", "active": active}))
        .await;
}

/// These are the words of the user, or what comes of them. An empty answer:
/// the brain is through.
pub(super) async fn words(world: &World, role: &str, text: &str) {
    let words = json!({"role": role, "text": text, "final": true});
    world.say("live.transcript", words).await;
}

/// Somebody says something in the room, for whomever.
async fn is_said(world: &World, text: &str) {
    talks(world, true).await;
    pass(world, 3).await;
    talks(world, false).await;
    words(world, "user", text).await;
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
    for (live, says) in [
        (true, "🎉 Updated to 1.2.3"),
        (false, "🎉 Updated to 1.2.3. Still muted: press Control twice to unmute"),
    ] {
        let mut world = World::new();
        world.settings.live = live;
        world.updates.arrived.set(Version::read("1.2.3"));
        world.start();
        settle().await;
        assert_eq!(world.scene().bubble.as_deref(), Some(says));
        assert_eq!(world.scene().keys.is_some(), !live, "one sees what to press");
        assert_eq!(world.updates.arrived.get(), None);
    }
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
    assert_eq!(tick(&world).await, 0);
    assert!(world.view().update.is_some());
    world.set("updates = false");
    world.change(|settings| settings.model = Some(GEMINI.into())).await;
    world.until(|view| view.asks).await;
    assert_eq!((world.updates.is_looking(), world.view().update), (false, None));
    assert_eq!(after(&world, 2 * QUIET).await, 0);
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
async fn it_looks_at_once_when_they_look_at_the_version() {
    let world = World::ready().await;
    world.updates.tell(Update::UpToDate);
    world.wish(Wish::SeeVersion).await;
    assert_eq!(world.updates.looks.get(), 1);
    assert_eq!(world.view().update, Some(Update::UpToDate), "until there is news");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_newer_version_begins_when_nobody_would_notice() {
    let mut world = World::ready().await;
    world.updates.is_here.set(true);
    assert_eq!(tick(&world).await, 0, "it has just begun");
    assert_eq!(after(&world, QUIET - 1).await, 0);
    assert_eq!(after(&world, 1).await, 1, "it waits for nobody to tell it so");
    let app = world.running.take().unwrap().app;
    timeout(Duration::from_secs(8), app).await.expect("it makes room");
    assert!(world.mac.looks_at().is_none());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_app_goes_on_until_the_newer_one_has_its_place() {
    let world = quiet().await;
    world.updates.is_here.set(false);
    assert_eq!((tick(&world).await, tick(&world).await), (1, 1), "it is tried again");
    world.see().await;
    assert_eq!(after(&world, QUIET).await, 0, "but only once each time");
    world.wish(Wish::Ask("open Notes".into())).await;
    assert!(world.brain().heard().iter().any(asked("open Notes")));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_while_somebody_does_something() {
    let world = quiet().await;
    world.task(1, "active", "Open Notes").await;
    pass(&world, 600).await;
    assert_eq!(tick(&world).await, 0, "a task goes on");
    world.task(1, "done", "Open Notes").await;
    pass(&world, QUIET - 1).await;
    assert_eq!(tick(&world).await, 0, "they look at what came of it");
    world.wish(Wish::SeePermissions).await;
    pass(&world, QUIET - 1).await;
    assert_eq!(tick(&world).await, 0, "they looked at something");
    world.label("Thinking").await;
    pass(&world, 600).await;
    assert_eq!(tick(&world).await, 0, "an answer is on its way");
    world.label("Listening").await;
    world.wish(Wish::Talk(true)).await;
    pass(&world, 12).await;
    assert_eq!(tick(&world).await, 0, "they hold the talk keys");
}

/// They would have to say it once more.
#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_for_what_they_said_without_internet() {
    let world = listening().await;
    world.internet(false).await;
    is_said(&world, "open the mail").await;
    pass(&world, 600).await;
    assert_eq!(tick(&world).await, 0, "it waits");
    world.internet(true).await;
    assert_eq!(after(&world, 2 * QUIET).await, 0, "somebody thinks about it");
    words(&world, "agent", "").await;
    assert_eq!(world.updates.installs.get(), 1);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_until_its_speech_model_is_here() {
    let mut world = World::new();
    world.brains.speech_models.replace(vec![speech_model(EAR, false)]);
    world.updates.is_here.set(true);
    world.start();
    pass(&world, 600).await;
    assert_eq!(tick(&world).await, 0, "it comes");
    world.brains.speech_models.replace(vec![speech_model(EAR, true)]);
    world.brains.download.take().unwrap().end(Ok(()));
    assert_eq!(after(&world, QUIET).await, 1);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_while_they_sign_in_to_claude() {
    let claude = |missing: Option<Missing>| Provider {
        missing,
        ..provider("claude-code", missing.map(|_| "Sign in to Claude Code."))
    };
    let mut world = World::live();
    world.brains.providers.replace(vec![claude(Some(Missing::SignIn))]);
    world.updates.is_here.set(true);
    world.start();
    world.until(|view| view.claude.is_some()).await;
    world.wish(Wish::Claude).await;
    pass(&world, 600).await;
    assert_eq!(tick(&world).await, 0, "the page is open in their browser");
    world.brains.providers.replace(vec![claude(None)]);
    world.brains.claude.end(Ok(()));
    assert_eq!(after(&world, 1).await, 1);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn live_that_is_only_on_does_not_keep_it_waiting() {
    let world = listening().await;
    assert_eq!(tick(&world).await, 1);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_until_it_has_answered_what_somebody_said() {
    let world = listening().await;
    talks(&world, true).await;
    pass(&world, 600).await;
    assert_eq!(tick(&world).await, 0, "they talk");
    talks(&world, false).await;
    words(&world, "user", "Open Notes").await;
    assert_eq!(after(&world, 2 * QUIET).await, 0, "the answer takes its time");
    words(&world, "agent", "Done.").await;
    assert_eq!(after(&world, 2 * QUIET).await, 0, "there may be more of it");
    words(&world, "agent", "").await;
    assert_eq!(world.updates.installs.get(), 1, "nothing is left to do");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn they_have_time_to_look_at_what_it_did() {
    let world = listening().await;
    is_said(&world, "Open Notes").await;
    world.say("say", json!({"text": "Done."})).await;
    words(&world, "agent", "").await;
    assert_eq!(world.scene().bubble.as_deref(), Some("Done."));
    assert_eq!(tick(&world).await, 0);
    assert_eq!(after(&world, QUIET - 1).await, 0);
    assert_eq!(after(&world, 1).await, 1);

    // It takes 21 seconds to read this, and about as long to say it.
    let world = listening().await;
    world.say("say", json!({"text": "x".repeat(300)})).await;
    assert_eq!(tick(&world).await, 0);
    assert_eq!(after(&world, 20).await, 0);
    assert_eq!(after(&world, 2).await, 1);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn talk_that_was_not_for_it_leaves_a_gap_as_soon_as_it_knows() {
    let world = listening().await;
    talks(&world, true).await;
    assert_eq!(tick(&world).await, 0, "it may be for it");
    for _ in 0..20 {
        is_said(&world, "and then she said").await;
    }
    assert_eq!(world.updates.installs.get(), 0, "nobody knows yet");
    world.say("order.ended", over(1.0, "and then she said", "silent")).await;
    words(&world, "agent", "").await;
    assert_eq!(world.updates.installs.get(), 1, "at once: they go on in a moment");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_does_not_wait_for_ever_for_an_answer() {
    let world = listening().await;
    // Some services do not say that they have nothing to say.
    is_said(&world, "and then she said").await;
    assert_eq!(tick(&world).await, 0);
    assert_eq!(after(&world, 59).await, 0);
    assert_eq!(after(&world, 1).await, 1);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_comes_back_as_it_was() {
    let mut world = listening().await;
    world.change(|settings| settings.tolerance = Tolerance::Assistive).await;
    pass(&world, QUIET).await;
    assert_eq!(tick(&world).await, 1);
    let app = world.running.take().unwrap().app;
    timeout(Duration::from_secs(8), app).await.expect("it makes room");

    world.settings = Settings::load(&settings_file(&world.places()));
    world.start();
    world.until(|view| view.doing.is_some()).await;
    settle().await;
    world.speak(&[1]).await;
    lives(&world).await;
    assert_eq!(world.view().settings.tolerance, Tolerance::Assistive);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_happens_by_itself_does_not_keep_it_waiting() {
    let world = quiet().await;
    world.see().await;
    world.say("live.state", json!({"on": false})).await;
    assert_eq!(tick(&world).await, 1);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_a_minute_while_a_window_of_its_own_is_open() {
    for (what, layer) in [
        ("the settings", 0),
        ("a menu", 101),
        ("a drawing", 997),
        ("an answer", 999),
    ] {
        let world = quiet().await;
        open(&world, layer, 200.0);
        assert_eq!(tick(&world).await, 0, "{what}");
        assert_eq!(after(&world, 59 - QUIET).await, 0, "{what}");
        assert_eq!(after(&world, 1).await, 1, "{what} was left open");
    }
    let world = quiet().await;
    open(&world, 25, 200.0);
    assert_eq!(tick(&world).await, 1, "the box of the icon says that it comes");
    let world = quiet().await;
    world.mac.desk.open_window(8, EDITOR, SCREEN);
    open(&world, 25, 30.0);
    open(&world, freefall_stage::COMPANION, 200.0);
    open(&world, freefall_stage::LIST, 200.0);
    assert_eq!(tick(&world).await, 1, "these can be there for days");
}
