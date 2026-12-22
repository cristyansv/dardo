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
    world.mac.offline.set(true);
    world.start();
    settle().await;
    ends(&world, Err("no server answered")).await;
    let waits = world.view().live_waits.unwrap();
    assert_eq!(waits.full, "No internet. I go on when it is back.");
    assert_eq!(comes(&world), Some((EAR.into(), Err(waits.full))));
    sleep(Duration::from_secs(11)).await;
    world.mac.offline.set(false);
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
        world.secrets.set("GEMINI_API_KEY", "k").unwrap();
        world.secrets.set("OPENAI_API_KEY", "k").unwrap();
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
