//! Whoever has never used it is told what to say, where it lives, and what it
//! waits for.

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
    assert_eq!(scene.bubble.as_deref(), Some("I live up here. Control twice mutes me."));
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
    let control = Ok(TalkKey::ControlTwice);
    let theirs = Ok(TalkKey::Keys("option+cmd+k".parse().unwrap()));
    for (icon, keys, live, says) in [
        (
            None,
            control.clone(),
            true,
            "I live in the menu bar. Control twice mutes me.",
        ),
        (Some(ICON), theirs, true, "I live up here. ⌥⌘K mutes me."),
        (
            Some(ICON),
            Err("Another app uses them.".to_owned()),
            true,
            "I live up here.",
        ),
        (Some(ICON), control, false, "I live up here."),
    ] {
        let world = new_here().await;
        let seen = keys.as_ref().ok().filter(|_| live).map(TalkKey::keys);
        world.wish(Wish::TalkKeys(keys)).await;
        world.task(1, "active", "Open Notes").await;
        world.task(1, "done", "Open Notes").await;
        assert!(looks(&world).await);
        world.change(move |settings| settings.live = live).await;
        world.wish(Wish::Icon(icon)).await;
        assert_eq!(world.scene().bubble.as_deref(), Some(says));
        assert_eq!(world.scene().keys, seen);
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

/// The same, and its speech model is not here yet. Its place is known.
async fn deaf(icon: Option<Point>) -> World {
    let mut world = World::live();
    world.settings.welcomed = false;
    world.brains.speech_models.replace(vec![speech_model(EAR, false)]);
    world.start();
    world.until(|view| view.seeks_icon).await;
    assert_eq!(hint(&world), None, "it does not know yet where to say it");
    world.wish(Wish::Icon(icon)).await;
    assert!(!world.view().seeks_icon);
    world
}

/// What stands there, and where.
fn waits(world: &World) -> (Option<String>, Option<Point>) {
    (hint(world), world.scene().goes_to)
}

fn at_the_icon(words: &str) -> (Option<String>, Option<Point>) {
    (Some(words.to_owned()), Some(ICON))
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_it_waits_for_is_where_it_lives() {
    let world = deaf(Some(ICON)).await;
    assert_eq!(waits(&world), at_the_icon("Loading, 0%"));
    let download = world.brains.download.take().unwrap();
    download.tell(0.624);
    settle().await;
    assert_eq!(waits(&world), at_the_icon("Loading, 62%"));

    world.internet(false).await;
    download.end(Err("no server answered".into()));
    settle().await;
    let offline = at_the_icon("No internet. I'll go on when it's back.");
    assert_eq!(waits(&world), offline);
    sleep(Duration::from_secs(3)).await;
    assert_eq!((waits(&world), world.scene().is_offline), (offline, true));
    sleep(Duration::from_secs(8)).await;
    world.internet(true).await;
    let download = world.brains.download.take().unwrap();
    download.tell(0.63);
    settle().await;
    assert_eq!(waits(&world), at_the_icon("Loading, 63%"), "it is back");
    world.brains.speech_models.replace(vec![speech_model(EAR, true)]);
    download.end(Ok(()));
    settle().await;
    assert_eq!(waits(&world), (None, None));
    world.speak(&[1]).await;
    lives(&world).await;
    assert_eq!(waits(&world), (Some(SAY.to_owned()), None), "that is by the pointer");
}

#[tokio::test(flavor = "local")]
async fn its_open_menu_says_that_too() {
    let world = deaf(Some(ICON)).await;
    world.wish(Wish::Menu(true)).await;
    assert_eq!(waits(&world), (None, None));
    assert!(!world.view().seeks_icon);
    world.wish(Wish::Menu(false)).await;
    assert!(world.view().seeks_icon, "it may be elsewhere by now");
    world.wish(Wish::Icon(Some(ICON))).await;
    assert_eq!(waits(&world), at_the_icon("Loading, 0%"));
}

#[tokio::test(flavor = "local")]
async fn without_an_icon_it_is_said_by_the_pointer() {
    let world = deaf(None).await;
    assert_eq!(waits(&world), (Some("Loading, 0%".to_owned()), None));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_is_not_said_there_when_they_have_more_to_do_or_know_it() {
    let without_a_model = || {
        let world = World::live();
        world.brains.speech_models.replace(vec![speech_model(EAR, false)]);
        world
    };
    let mut lacks = without_a_model();
    lacks.settings.welcomed = false;
    let access = (Permission::Accessibility, Access::NotAsked);
    lacks.mac.access.borrow_mut().extend([access]);
    for mut world in [without_a_model(), lacks] {
        world.start();
        world.until(|view| view.download.is_some()).await;
        settle().await;
        assert_eq!((world.view().seeks_icon, waits(&world)), (false, (None, None)));
    }
}
