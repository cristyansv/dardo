//! Another app uses the microphone, as on a call.

use super::diary::control_twice;
use super::updating::{talks, words};
use super::*;

const LINE: &str = "Zoom uses the microphone. I'll listen again after that.";

/// These use one from now on, and nobody else.
async fn others_are(world: &World, names: &[&str]) {
    world.sound.others_are(names);
    settle().await;
}

/// So many milliseconds go by. What is open hears the room.
async fn pass(world: &World, ms: u64) {
    let start = Instant::now();
    loop {
        let left = Duration::from_millis(ms).saturating_sub(start.elapsed());
        if left.is_zero() {
            break settle().await;
        }
        sleep(left.min(Duration::from_secs(1))).await;
        settle().await;
        if world.sound.is_open() {
            world.speak(&[0]).await;
        }
    }
}

/// Live is on, and hears nobody.
async fn on_a_call() -> World {
    let world = World::hearing().await;
    others_are(&world, &["Zoom"]).await;
    pass(&world, 500).await;
    world.brain().heard();
    assert!(!world.sound.is_open());
    world
}

/// "Join my meeting": what they asked for makes the call.
async fn joins_a_meeting() -> World {
    let world = World::hearing().await;
    talks(&world, true).await;
    talks(&world, false).await;
    words(&world, "user", "Join my meeting").await;
    world.label("Working").await;
    others_are(&world, &["Zoom"]).await;
    pass(&world, 500).await;
    assert!(!world.sound.is_open() && world.brain().heard().is_empty());
    world.brain().voice();
    world
}

/// What the menu says of it.
fn waits(world: &World) -> Option<String> {
    match world.view().talk {
        Talk::Waits(why) => Some(why),
        _ => None,
    }
}

fn says(world: &World) -> Option<String> {
    world.scene().bubble
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn on_a_call_it_hears_nothing_and_then_it_listens_again() {
    let world = World::hearing().await;
    let settings = settings_file(&world.places());
    fs::remove_file(&settings).unwrap();
    talks(&world, true).await;
    others_are(&world, &["Zoom"]).await;
    pass(&world, 499).await;
    assert!(world.sound.is_open(), "it may only try it");
    pass(&world, 1).await;
    assert!(!world.sound.is_open());
    let heard = world.brain().heard();
    assert!(
        matches!(heard[..], [ClientEvent::LiveStop]),
        "what was half heard is for nobody: {heard:?}"
    );
    assert_eq!(waits(&world).as_deref(), Some("Zoom uses the microphone"));
    assert_eq!((says(&world).as_deref(), &*world.scene().pill), (Some(LINE), ""));
    let view = world.view();
    assert_eq!(
        (view.status(), view.live_waits),
        (Status::Ready, None),
        "as when it is muted"
    );
    assert!(view.settings.live, "nobody muted it");

    pass(&world, 3_600_000).await;
    assert_eq!(
        (says(&world), world.sound.opened.borrow().len()),
        (None, 1),
        "once is enough"
    );
    others_are(&world, &[]).await;
    pass(&world, 999).await;
    assert!(!world.sound.is_open(), "it may only change to another one");
    pass(&world, 1).await;
    assert!(world.sound.is_open());
    world.speak(&[1]).await;
    lives(&world).await;
    assert!(matches!(world.view().talk, Talk::Live { .. }));
    assert_eq!((begins(&world), says(&world)), (1, None), "they see that it listens");
    assert!(!settings.exists(), "nothing of it is saved");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_try_and_another_microphone_are_no_news() {
    let world = World::hearing().await;
    for _ in 0..5 {
        others_are(&world, &["Zoom"]).await;
        pass(&world, 400).await;
        others_are(&world, &[]).await;
        pass(&world, 200).await;
    }
    assert_eq!((waits(&world), says(&world)), (None, None));
    assert!(world.sound.is_open() && world.brain().heard().is_empty());

    others_are(&world, &["Zoom"]).await;
    pass(&world, 60_000).await;
    for _ in 0..5 {
        others_are(&world, &[]).await;
        pass(&world, 900).await;
        others_are(&world, &["Zoom"]).await;
        pass(&world, 900).await;
        assert_eq!((waits(&world).is_some(), says(&world)), (true, None));
    }
    assert_eq!(world.sound.opened.borrow().len(), 1);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_call_from_before_counts_too() {
    let mut world = World::live();
    world.sound.others_are(&["Zoom"]);
    world.start();
    world.until(|view| matches!(view.talk, Talk::Waits(_))).await;
    assert_eq!(says(&world).as_deref(), Some(LINE));
    pass(&world, 60_000).await;
    assert!(world.sound.opened.borrow().is_empty(), "not for a moment");
    others_are(&world, &[]).await;
    pass(&world, 1000).await;
    assert!(world.sound.is_open());

    // They unmute it while they talk to somebody.
    let world = World::ready().await;
    others_are(&world, &["Zoom"]).await;
    pass(&world, 60_000).await;
    assert_eq!((waits(&world), says(&world)), (None, None), "nobody listens anyway");
    world.wish(Wish::Live(true)).await;
    assert_eq!((waits(&world).is_some(), says(&world).as_deref()), (true, Some(LINE)));
    pass(&world, 60_000).await;
    assert!(world.sound.opened.borrow().is_empty());
    others_are(&world, &[]).await;
    pass(&world, 1000).await;
    world.speak(&[1]).await;
    assert_eq!(says(&world), None, "they know it already");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_hears_them_all_the_same_if_they_want_that() {
    for way in ["Control twice", "their own keys", "the menu"] {
        let world = on_a_call().await;
        let settings = settings_file(&world.places());
        fs::remove_file(&settings).unwrap();
        match way {
            "Control twice" => control_twice(&world).await,
            "their own keys" => world.tap().await,
            _ => world.wish(Wish::Live(false)).await,
        }
        world.speak(&[1]).await;
        lives(&world).await;
        assert_eq!(begins(&world), 1, "{way}");
        assert_eq!(
            (waits(&world), says(&world).as_deref()),
            (None, Some("Listening")),
            "{way}"
        );
        // It changes to another one.
        others_are(&world, &[]).await;
        pass(&world, 900).await;
        others_are(&world, &["Zoom"]).await;
        pass(&world, 60_000).await;
        assert!(world.sound.is_open(), "{way}: for as long as the call lasts");
        others_are(&world, &[]).await;
        pass(&world, 60_000).await;
        assert!(world.sound.is_open() && world.brain().heard().is_empty(), "{way}");
        assert!(
            world.view().settings.live && !settings.exists(),
            "{way}: it is no switch"
        );

        others_are(&world, &["Zoom"]).await;
        pass(&world, 500).await;
        assert!(!world.sound.is_open(), "{way}: that is the next call");
        assert_eq!(says(&world).as_deref(), Some(LINE), "{way}");
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn that_they_want_it_all_the_same_is_said_of_one_app() {
    let world = on_a_call().await;
    control_twice(&world).await;
    others_are(&world, &["Zoom", "Dictation"]).await;
    pass(&world, 500).await;
    assert_eq!(waits(&world).as_deref(), Some("Dictation uses the microphone"));
    assert!(says(&world).unwrap().starts_with("Dictation uses"));
    others_are(&world, &["Zoom"]).await;
    pass(&world, 1000).await;
    assert_eq!((waits(&world), world.sound.is_open()), (None, true));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_for_all_of_them_and_says_so_once() {
    let world = on_a_call().await;
    others_are(&world, &["Zoom", "Dictation"]).await;
    pass(&world, 60_000).await;
    others_are(&world, &["Dictation"]).await;
    pass(&world, 60_000).await;
    assert_eq!(waits(&world).as_deref(), Some("Dictation uses the microphone"));
    // Another session begins.
    world.change(|settings| settings.ask_first = true).await;
    world.after_sessions(1).await;
    assert_eq!((waits(&world).is_some(), says(&world)), (true, None));
    others_are(&world, &[]).await;
    pass(&world, 1000).await;
    assert!(world.sound.is_open());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn who_mutes_it_meanwhile_finds_it_muted() {
    let world = on_a_call().await;
    control_twice(&world).await;
    pass(&world, 1000).await;
    control_twice(&world).await;
    assert_eq!(says(&world).as_deref(), Some("Muted. Press Control twice to unmute."));
    others_are(&world, &[]).await;
    pass(&world, 60_000).await;
    assert!(!world.view().settings.live && !world.sound.is_open());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn on_a_call_they_can_hold_the_keys() {
    let world = on_a_call().await;
    world.wish(Wish::Talk(true)).await;
    assert_eq!((world.view().talk, &*world.scene().pill), (Talk::Held, "Listening"));
    world.speak(&[1, 2]).await;
    world.let_go().await;
    let heard = world.brain().heard();
    assert!(matches!(heard[..], [ClientEvent::InputAudioEnd(_)]), "{heard:?}");
    assert_eq!(
        (world.brain().voice().ends_with(&[1, 2]), world.sound.is_open()),
        (true, false)
    );
    assert!(waits(&world).is_some(), "it goes on after the call");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_it_does_goes_on_when_a_call_begins() {
    let world = joins_a_meeting().await;
    assert_eq!(world.view().status(), Status::Working);
    // It thinks between two steps.
    for (label, status) in [("Listening", Status::Ready), ("Working", Status::Working)] {
        world.label(label).await;
        pass(&world, 5000).await;
        assert_eq!((world.view().status(), waits(&world).is_some()), (status, true));
    }
    world.label("Listening").await;
    let seen = world.scene();
    assert_eq!((&*seen.pill, seen.voice), ("", 0.0), "nobody hears them");
    assert!(world.brain().heard().is_empty());
    words(&world, "agent", "").await;
    assert!(
        matches!(world.brain().heard()[..], [ClientEvent::LiveStop]),
        "it is through"
    );

    // The call was over before.
    let world = joins_a_meeting().await;
    others_are(&world, &[]).await;
    pass(&world, 1000).await;
    world.speak(&[7]).await;
    assert!(world.brain().voice().ends_with(&[7]) && world.brain().heard().is_empty());

    // They said "mute" as the last thing before it.
    let world = joins_a_meeting().await;
    world.say("live.state", json!({"on": false, "muted": true})).await;
    assert!(!world.view().settings.live);

    // What they say to somebody else would be a part of it.
    let world = joins_a_meeting().await;
    talks(&world, true).await;
    assert!(matches!(world.brain().heard()[..], [ClientEvent::LiveStop]));
}

/// The keys alone would begin something new, and end that.
#[tokio::test(flavor = "local", start_paused = true)]
async fn while_it_works_on_a_call_they_can_say_more_of_that() {
    for holds in [false, true] {
        let world = joins_a_meeting().await;
        match holds {
            true => world.wish(Wish::Talk(true)).await,
            false => control_twice(&world).await,
        }
        world.speak(&[7]).await;
        assert!(world.brain().voice().ends_with(&[7]), "holds them: {holds}");
        if holds {
            world.let_go().await;
        }
        assert!(world.sound.is_open() && world.brain().heard().is_empty());
        assert_eq!((waits(&world), says(&world).as_deref()), (None, Some("Listening")));
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_is_missing_anyway_comes_first() {
    let mut world = World::live();
    world.brains.speech_models.replace(vec![speech_model(EAR, false)]);
    world.sound.others_are(&["Zoom"]);
    world.start();
    pass(&world, 60_000).await;
    let view = world.view();
    assert_eq!(view.talk, Talk::LiveStarts);
    assert_eq!(view.live_waits.unwrap().short, "Live waits for its speech model");
    assert_eq!(says(&world), None, "it could not listen after that");
}

/// Who begins a call may take another device, and the microphone goes with
/// that.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_it_lost_is_no_news_on_a_call() {
    let world = World::hearing().await;
    world.sound.tell(Heard::Lost("it was unplugged".into()));
    others_are(&world, &["Zoom"]).await;
    assert!(world.view().live_waits.is_some());
    pass(&world, 60_000).await;
    let view = world.view();
    assert_eq!((view.status(), view.live_waits), (Status::Ready, None));
    assert_eq!(waits(&world).as_deref(), Some("Zoom uses the microphone"));
    assert_eq!(world.sound.opened.borrow().len(), 1, "nobody looks for it now");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_call_can_be_followed_in_the_diary() {
    let world = World::hearing().await;
    world.diary.read();
    others_are(&world, &["Zoom"]).await;
    pass(&world, 500).await;
    assert_eq!(
        world.diary.read(),
        [
            "The microphone closes",
            "Live stops",
            "Zoom uses the microphone: Live waits"
        ]
    );
    world.wish(Wish::Live(false)).await;
    world.speak(&[1]).await;
    assert_eq!(
        world.diary.read(),
        ["Live listens all the same, by the menu", "Live starts"]
    );
}

/// macOS tells nothing of them, or not any more.
#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_for_nobody_it_hears_nothing_of() {
    let world = on_a_call().await;
    world.sound.others_are_unknown();
    pass(&world, 1000).await;
    assert_eq!((waits(&world), world.sound.is_open()), (None, true));
}

#[tokio::test(flavor = "local")]
async fn nobody_asks_for_them_once_the_app_has_ended() {
    let mut world = World::ready().await;
    assert!(world.sound.is_asked());
    let Running { wishes, app, .. } = world.running.take().unwrap();
    drop(wishes);
    app.await;
    assert!(!world.sound.is_asked());
}
