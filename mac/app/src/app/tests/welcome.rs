//! Whoever has never used it is told what to say, and where it lives.

use super::*;

const SAY: &str = "Say “open Notes”";
const ICON: Point = Point::new(300.0, 24.0);

/// Live hears somebody who has never told it anything.
async fn new_here() -> World {
    let mut world = World::live();
    world.settings.welcomed = false;
    world.start();
    world.until(|view| view.doing.is_some()).await;
    settle().await;
    assert_eq!(world.scene().hint, None, "it does not hear them yet");
    world.speak(&[1]).await;
    lives(&world).await;
    world
}

fn hint(world: &World) -> Option<String> {
    world.scene().hint
}

async fn talks(world: &World, is_talking: bool) {
    let activity = json!({"who": "user", "active": is_talking});
    world.say("live.activity", activity).await;
}

/// What it does once they have seen what it did.
async fn looks(world: &World) -> bool {
    sleep(Duration::from_millis(2100)).await;
    world.view().seeks_icon
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn they_are_told_what_to_say_until_it_has_done_something() {
    let world = new_here().await;
    assert_eq!(hint(&world).as_deref(), Some(SAY));
    talks(&world, true).await;
    assert_eq!(hint(&world), None, "they say something");
    talks(&world, false).await;
    assert_eq!(hint(&world).as_deref(), Some(SAY), "it was a noise");
    world.label("Thinking").await;
    assert_eq!(hint(&world), None);
    world.label("Listening").await;
    assert_eq!(hint(&world).as_deref(), Some(SAY), "nothing came of it");
    world.wish(Wish::Live(false)).await;
    assert_eq!(hint(&world), None, "it does not hear them");

    let world = new_here().await;
    world.task(1, "active", "Open Notes").await;
    assert_eq!(hint(&world), None);
    world.task(1, "done", "Open Notes").await;
    assert_eq!(hint(&world), None, "they know now");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_shows_them_once_where_it_lives() {
    let world = new_here().await;
    world.task(1, "active", "Open Notes").await;
    world.task(1, "done", "Open Notes").await;
    assert!(!world.view().seeks_icon, "they look at what it did");
    assert!(looks(&world).await);
    world.wish(Wish::Icon(Some(ICON))).await;
    let scene = world.scene();
    assert_eq!(scene.goes_to, Some(ICON));
    assert_eq!(scene.bubble.as_deref(), Some("I live up here. ⌃Space mutes me."));
    assert!(Settings::load(&settings_file(&world.places())).welcomed);

    world.task(2, "active", "Open Mail").await;
    world.task(2, "done", "Open Mail").await;
    assert!(!looks(&world).await && hint(&world).is_none());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_goes_there_once_nobody_waits_for_it() {
    let world = new_here().await;
    world.say("say", json!({"text": "It is Tuesday."})).await;
    assert!(!looks(&world).await, "they read it");
    world.task(1, "active", "Open Notes").await;
    assert!(!looks(&world).await && !looks(&world).await, "it has more to do");
    world.task(1, "done", "Open Notes").await;
    talks(&world, true).await;
    assert!(!looks(&world).await, "they talk");
    talks(&world, false).await;
    assert!(looks(&world).await);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_it_says_there_is_so() {
    let elsewhere = Shortcut::talk_elsewhere();
    for (icon, keys, live, says) in [
        (
            None,
            Ok(Shortcut::talk()),
            true,
            "I live in the menu bar. ⌃Space mutes me.",
        ),
        (Some(ICON), Ok(elsewhere), true, "I live up here. ⌃⇧Space mutes me."),
        (
            Some(ICON),
            Err("Another app uses them.".to_owned()),
            true,
            "I live up here.",
        ),
        (Some(ICON), Ok(Shortcut::talk()), false, "I live up here."),
    ] {
        let world = new_here().await;
        world.wish(Wish::TalkKeys(keys)).await;
        world.change(move |settings| settings.live = live).await;
        world.wish(Wish::Icon(icon)).await;
        assert_eq!(world.scene().bubble.as_deref(), Some(says));
        assert_eq!(world.scene().goes_to, icon);
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn whoever_knows_it_hears_nothing_of_this() {
    let world = World::hearing().await;
    assert_eq!(hint(&world), None);
    world.task(1, "active", "Open Notes").await;
    world.task(1, "done", "Open Notes").await;
    assert!(!looks(&world).await);
}
