//! The speech model comes by itself.

use super::*;

const OTHER: &str = "parakeet:v3";

/// They have Live as they find it, and no speech model is here.
fn new_here() -> World {
    let world = World::live();
    let models = [EAR, OTHER].map(|spec| speech_model(spec, false));
    world.brains.speech_models.replace(models.into());
    world
}

/// Which is fetched now, and how much of it is here.
fn comes(world: &World) -> Option<(String, Result<f64, String>)> {
    world.view().download.map(|download| (download.spec, download.share))
}

async fn is_told(world: &World, share: f64) {
    world.brains.download.borrow().as_ref().unwrap().tell(share);
    settle().await;
}

async fn ends(world: &World, how: Result<(), &str>) {
    let download = world.brains.download.take().unwrap();
    if how.is_ok() {
        world.brains.speech_models.replace(vec![speech_model(EAR, true)]);
    }
    download.end(how.map_err(String::from));
    settle().await;
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn live_fetches_it_and_waits_for_it() {
    let mut world = new_here();
    world.start();
    sleep(Duration::from_secs(60)).await;
    let view = world.view();
    assert_eq!((view.problem, world.sound.is_open()), (None, false));
    assert_eq!(view.live_waits.unwrap().short, "Live waits for its speech model");
    assert_eq!(comes(&world), Some((EAR.into(), Ok(0.0))), "nobody asked for it");
    is_told(&world, 0.5).await;
    assert_eq!(comes(&world), Some((EAR.into(), Ok(0.5))));
    // They can hold the keys meanwhile.
    world.wish(Wish::Talk(true)).await;
    assert_eq!(world.view().talk, Talk::Held);
    world.speak(&[1]).await;
    // It is here, and nobody takes the word from them.
    ends(&world, Ok(())).await;
    assert_eq!((comes(&world), world.view().speech[0].is_here), (None, true));
    world.speak(&[1]).await;
    world.let_go().await;
    let heard = world.brain().heard();
    let is_the_end = |event: &ClientEvent| matches!(event, ClientEvent::InputAudioEnd(_));
    assert!(heard.iter().any(is_the_end), "{heard:?}");
    assert_eq!(world.brains.started().len(), 1);
    assert_eq!((world.view().live_waits, world.sound.is_open()), (None, true));
}

/// It takes up to a second until its link is up. What they say to it before
/// that is lost.
#[tokio::test(flavor = "local", start_paused = true)]
async fn with_a_headset_it_listens_only_once_that_hears() {
    let world = World::ready().await;
    world.wish(Wish::Talk(true)).await;
    assert_eq!(world.scene().pill, "Listening", "one with a wire hears at once");
    let is_silent = async |world: &World| {
        world.sound.tell(Heard::Opened("AirPods".into()));
        for _ in 0..20 {
            world.speak(&[0]).await;
            assert_eq!((world.view().talk, &*world.scene().pill), (Talk::Held, ""));
        }
    };
    is_silent(&world).await;
    world.sound.tell(Heard::Hears);
    world.speak(&[1]).await;
    assert_eq!(world.scene().pill, "Listening");
    is_silent(&world).await;
    // Whatever it was, the brain gets it.
    world.let_go().await;
    assert_eq!((world.brain().voice().len(), &*world.scene().pill), (41, ""));
}

/// The brain gets ready meanwhile.
#[tokio::test(flavor = "local", start_paused = true)]
async fn who_unmutes_with_a_headset_hears_when_they_can_talk() {
    let world = World::ready().await;
    world.tap().await;
    world.sound.tell(Heard::Opened("AirPods".into()));
    world.speak(&[0]).await;
    lives(&world).await;
    world.speak(&[0]).await;
    let says = |world: &World| (world.scene().pill, world.scene().bubble);
    assert_eq!((begins(&world), says(&world)), (1, (String::new(), None)));
    world.sound.tell(Heard::Hears);
    settle().await;
    assert_eq!(says(&world), ("Listening".into(), Some("Listening".into())));

    // It hangs up while the agent works, and is called once more.
    world.label("Working").await;
    world.sound.tell(Heard::Opened("AirPods".into()));
    world.speak(&[0]).await;
    world.sound.tell(Heard::Hears);
    world.speak(&[1]).await;
    assert_eq!(world.scene().pill, "Working");
}

/// They work at a screen on the desk, and their headset is in its case.
#[tokio::test(flavor = "local", start_paused = true)]
async fn behind_a_closed_lid_it_says_that_it_cannot_hear_them() {
    const SHORT: &str = "I can't hear you: the lid is closed";
    let mut world = World::live();
    world.start();
    world.until(|view| view.doing.is_some()).await;
    settle().await;
    world.sound.tell(Heard::Opened("MacBook Pro Microphone".into()));
    world.sound.tell(Heard::Shut);
    settle().await;
    let is_told = |world: &World| {
        let view = world.view();
        let waits = view.live_waits.as_ref().map(|why| &*why.short);
        assert_eq!((view.status(), waits), (Status::Starting, Some(SHORT)));
    };
    is_told(&world);
    assert_eq!(world.scene().pill, SHORT);
    assert_eq!(begins(&world), 0, "no brain waits for nothing");
    sleep(Duration::from_secs(600)).await;
    is_told(&world);
    assert!(world.sound.is_open(), "they can open the lid");

    // Their headset is there.
    world.sound.tell(Heard::Opened("AirPods".into()));
    world.sound.tell(Heard::Hears);
    world.speak(&[1]).await;
    assert_eq!((begins(&world), world.view().live_waits), (1, None));
    assert_eq!(world.scene().pill, "Listening");
    lives(&world).await;
    assert_eq!(world.view().status(), Status::Listening);

    // It goes back into its case, and what the agent does goes on.
    world.brain().heard();
    world.label("Working").await;
    world.sound.tell(Heard::Shut);
    settle().await;
    assert_eq!(world.view().status(), Status::Working);
    world.label("Listening").await;
    is_told(&world);
    world.speak(&[1]).await;
    assert_eq!(
        (world.view().status(), &*world.scene().pill),
        (Status::Listening, "Listening")
    );
    let heard = world.brain().heard();
    let begins_or_ends = |event: &ClientEvent| matches!(event, ClientEvent::LiveStart(_) | ClientEvent::LiveStop);
    assert!(!heard.iter().any(begins_or_ends), "{heard:?}");
}

/// Their headset went back into its case while they spoke, and the brain waited for the rest of the word for hours.
#[tokio::test(flavor = "local", start_paused = true)]
async fn what_they_are_saying_ends_where_the_sound_does() {
    let world = World::hearing().await;
    let silence = Some(3 * 24_000);
    let silent = |world: &World| {
        let voice = world.brain().voice();
        voice.iter().all(|sample| *sample == 0).then_some(voice.len())
    };
    world.speak(&[1]).await;
    assert_eq!(silent(&world), None);
    world.sound.tell(Heard::Shut);
    settle().await;
    assert_eq!(silent(&world), silence);

    world.speak(&[1]).await;
    assert_eq!(silent(&world), None);
    sleep(Duration::from_secs(1)).await;
    settle().await;
    assert_eq!(silent(&world), Some(0), "it may only be late");
    sleep(Duration::from_secs(2)).await;
    settle().await;
    assert_eq!(silent(&world), silence);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn with_the_talk_keys_they_hear_of_a_closed_lid_too() {
    let world = World::ready().await;
    world.wish(Wish::Talk(true)).await;
    world.sound.tell(Heard::Shut);
    settle().await;
    assert!(world.brain().voice().is_empty(), "it ends when they let go");
    assert_eq!(world.scene().pill, "I can't hear you: the lid is closed");
    assert_eq!(world.view().status(), Status::Starting);
    world.let_go().await;
    assert_eq!((world.view().status(), world.view().live_waits), (Status::Ready, None));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_is_tried_again_after_a_while() {
    let mut world = new_here();
    world.start();
    settle().await;
    ends(&world, Err("HTTP 503")).await;
    let why = "The speech model did not come: HTTP 503. I try again by myself.";
    let failed = Some((EAR.into(), Err(why.to_owned())));
    assert_eq!(comes(&world), failed);
    assert_eq!(world.view().live_waits.unwrap().full, why);
    sleep(Duration::from_secs(9)).await;
    assert!(world.brains.download.borrow().is_none(), "not again at once");
    sleep(Duration::from_secs(2)).await;
    assert!(world.brains.download.borrow().is_some());
    sleep(Duration::from_secs(60)).await;
    assert_eq!(comes(&world), failed, "nothing has come yet");
    is_told(&world, 0.4).await;
    assert_eq!(comes(&world), Some((EAR.into(), Ok(0.4))));
    ends(&world, Ok(())).await;
    assert_eq!((world.view().live_waits, world.sound.is_open()), (None, true));
    sleep(Duration::from_secs(60)).await;
    assert_eq!(comes(&world), None);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn without_internet_it_says_only_that() {
    let mut world = new_here();
    world.mac.online(false);
    world.start();
    settle().await;
    ends(&world, Err("no server answered")).await;
    let waits = world.view().live_waits.unwrap();
    assert_eq!(waits.full, "No internet. I'll go on when it's back.");
    assert_eq!(comes(&world), Some((EAR.into(), Err(waits.full))));
    sleep(Duration::from_secs(11)).await;
    world.internet(true).await;
    ends(&world, Ok(())).await;
    assert_eq!((world.view().live_waits, world.sound.is_open()), (None, true));
}

/// macOS has a question for each, and the last one begins the app again.
#[tokio::test(flavor = "local", start_paused = true)]
async fn it_comes_while_macos_asks_for_the_rest() {
    let mut world = new_here();
    world.settings.agreed = None;
    world.lack(Permission::Microphone, Access::NotAsked);
    world.lack(Permission::Accessibility, Access::Denied);
    world.lack(Permission::Screen, Access::Denied);
    world.brains.break_with(Some("Claude Code is not installed."));
    world.start();
    sleep(Duration::from_secs(60)).await;
    assert_eq!(comes(&world), None, "they have not agreed yet");
    world.wish(Wish::Agree(true)).await;
    world.wish(Wish::Allow).await;
    assert_eq!(comes(&world), Some((EAR.into(), Ok(0.0))));
    ends(&world, Err("HTTP 503")).await;
    sleep(Duration::from_secs(11)).await;
    assert!(world.brains.download.borrow().is_some(), "again, too");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_is_the_one_that_somebody_needs() {
    let claude = "provider = 'claude-code:claude-sonnet-5-6'";
    let service = "stt = 'openai:gpt-4o-mini-transcribe'";
    let gemini = "live_provider = 'gemini-live:x'";
    for (config, live, fetched) in [
        (claude.into(), true, Some(EAR)),
        (claude.into(), false, Some(EAR)),
        (format!("{claude}\nlocal_stt = '{OTHER}'"), true, Some(OTHER)),
        (format!("{claude}\nstt = '{OTHER}'"), false, Some(OTHER)),
        (format!("{claude}\n{service}"), true, Some(EAR)),
        (format!("{claude}\n{service}\nlocal_stt = '{OTHER}'"), true, Some(OTHER)),
        (format!("{claude}\n{service}"), false, None),
        (format!("{claude}\n{service}\n{gemini}"), true, None),
        (format!("{claude}\nstt = 'off'"), false, None),
    ] {
        let mut world = new_here();
        world.give_key("GEMINI_API_KEY");
        world.give_key("OPENAI_API_KEY");
        (world.settings.model, world.settings.speech) = (None, None);
        world.settings.live = live;
        world.set(&config);
        world.start();
        sleep(Duration::from_secs(1)).await;
        let spec = comes(&world).map(|(spec, _)| spec);
        assert_eq!(spec.as_deref(), fetched, "{config}, Live: {live}");
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn another_one_does_its_work_until_then() {
    let mut world = new_here();
    let models = vec![speech_model(EAR, false), speech_model(OTHER, true)];
    world.brains.speech_models.replace(models);
    world.start();
    settle().await;
    assert_eq!(comes(&world), Some((EAR.into(), Ok(0.0))));
    assert_eq!((world.view().live_waits, world.sound.is_open()), (None, true));
    world.speak(&[1]).await;
    lives(&world).await;
    ends(&world, Ok(())).await;
    assert!(world.sound.is_open() && world.brains.started().len() == 1, "it goes on");
}
