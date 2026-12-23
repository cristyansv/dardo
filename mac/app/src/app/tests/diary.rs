//! What happened stands in the diary, and never what was said.

use freefall_update::Update;
use freefall_update::testing::release;

use super::updating::{talks, words};
use super::*;

/// They are not through with it.
async fn so_far(world: &World, role: &str, text: &str) {
    let words = json!({"role": role, "text": text, "final": false});
    world.say("live.transcript", words).await;
}

/// The talk keys that every Mac has.
pub(super) async fn control_twice(world: &World) {
    world.mac.touch(Takeover::Control(Twice::Down));
    world.mac.touch(Takeover::Control(Twice::Up));
    settle().await;
}

/// Those that begin with this.
fn lines(world: &World, with: &str) -> Vec<String> {
    let mut lines = world.diary.read();
    lines.retain(|line| line.starts_with(with));
    lines
}

#[tokio::test(flavor = "local")]
async fn it_says_when_the_internet_goes_and_comes_back() {
    let world = World::ready().await;
    world.diary.read();
    world.internet(false).await;
    world.internet(false).await;
    world.internet(true).await;
    assert_eq!(world.diary.read(), ["No internet", "There is internet"]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn whoever_reads_it_can_follow_a_talk() {
    let mut world = World::live();
    world.start();
    world.until(|view| view.doing.is_some()).await;
    settle().await;
    world.sound.tell(Heard::Opened("AirPods".into()));
    world.speak(&[1]).await;
    lives(&world).await;
    assert_eq!(
        world.diary.read(),
        [
            "Version 1.2.3 starts, Live is on",
            "Idle",
            "The microphone opens: AirPods",
            "Live starts",
            "Live listens, with claude-opus-5-6",
        ]
    );

    talks(&world, true).await;
    so_far(&world, "user", "open the").await;
    talks(&world, false).await;
    words(&world, "user", "open the budget").await;
    world.label("Thinking").await;
    world.label("Working").await;
    world
        .say("live.activity", json!({"who": "agent", "active": true}))
        .await;
    so_far(&world, "agent", "It is").await;
    words(&world, "agent", "It is open.").await;
    world.label("Listening").await;
    words(&world, "agent", "").await;
    assert_eq!(
        world.diary.read(),
        [
            "Somebody talks",
            "Heard 8 letters so far",
            "Nobody talks any more",
            "Heard 15 letters",
            "Thinks",
            "Works",
            "The model writes 11 letters",
            "Idle",
            "The model is through",
        ]
    );

    // It was for somebody else in the room.
    talks(&world, true).await;
    talks(&world, false).await;
    words(&world, "user", "are you coming").await;
    words(&world, "agent", "").await;
    assert_eq!(
        world.diary.read(),
        [
            "Somebody talks",
            "Nobody talks any more",
            "Heard 14 letters",
            "The model is through: silent",
        ]
    );

    control_twice(&world).await;
    assert_eq!(
        world.diary.read(),
        ["Live is off, by Control twice", "The microphone closes", "Live stops"]
    );
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_says_what_switched_live() {
    let world = World::hearing().await;
    let switches = || lines(&world, "Live is ");
    let esc_twice = async || {
        world.escape(None).await;
        world.escape(Some(Takeover::StopAll)).await;
    };
    world.diary.read();
    world.wish(Wish::Live(false)).await;
    assert_eq!(switches(), ["Live is off, by the menu"]);
    world.tap().await;
    assert_eq!(switches(), ["Live is on, by the talk keys"]);
    talks(&world, true).await;
    control_twice(&world).await;
    control_twice(&world).await;
    assert_eq!(
        switches(),
        ["Live is off, by Control twice", "Live is on, by Control twice"]
    );
    world.speak(&[1]).await;
    lives(&world).await;
    // In a terminal it means nothing to the app.
    esc_twice().await;
    assert_eq!(switches(), <[&str; 0]>::default());
    talks(&world, true).await;
    esc_twice().await;
    esc_twice().await;
    assert_eq!(switches(), ["Live is off, by Esc twice", "Live is on, by Esc twice"]);
    world.speak(&[1]).await;
    lives(&world).await;
    world.say("live.state", json!({"on": false, "muted": true})).await;
    assert_eq!(switches(), ["Live is off, by voice"]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_begins_as_they_left_it_and_says_how_it_ends() {
    let mut world = World::new();
    world.start();
    settle().await;
    assert_eq!(world.diary.read()[0], "Version 1.2.3 starts, Live is off");
    world.running = None;
    let mut world = World::ready().await;
    world.diary.read();
    let Running { wishes, app, .. } = world.running.take().unwrap();
    drop(wishes);
    app.await;
    assert_eq!(world.diary.read(), ["Ends: the user quits"]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_newer_version_is_told_once_and_when_it_has_its_place() {
    let world = World::ready().await;
    world.updates.is_here.set(true);
    world.diary.read();
    for _ in 0..8 {
        world.updates.tell(Update::Coming(release("1.2.4")));
        sleep(Duration::from_secs(1)).await;
        settle().await;
    }
    assert_eq!(
        world.diary.read(),
        ["Version 1.2.4 is there", "Ends: the newer version has its place"]
    );
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_microphone_that_fails_and_comes_back_can_be_followed() {
    let world = World::hearing().await;
    world.diary.read();
    sleep(Duration::from_secs(3)).await;
    world.speak(&[1]).await;
    world.sound.tell(Heard::Shut);
    world.speak(&[1]).await;
    world.sound.tell(Heard::Lost("there is no microphone".into()));
    settle().await;
    sleep(Duration::from_secs(2)).await;
    settle().await;
    world.sound.tell(Heard::Opened("MacBook Pro Microphone".into()));
    world.speak(&[1]).await;
    assert_eq!(
        world.diary.read(),
        [
            "The microphone gives no sound",
            "The microphone gives sound again",
            "Problem: I can't hear you: the lid is closed",
            "The microphone gives sound again",
            "The microphone fails: there is no microphone",
            "The microphone closes",
            "Live stops",
            "Problem: Live waits for the microphone",
            "The microphone opens: MacBook Pro Microphone",
            "Live starts",
        ]
    );
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_says_what_is_missing_and_that_it_is_not_any_more() {
    let mut world = World::live();
    world.lack(Permission::Accessibility, Access::Denied);
    world.start();
    settle().await;
    assert_eq!(
        lines(&world, "Problem"),
        ["Problem: Turn on Accessibility for Freefall"]
    );
    world.lack(Permission::Accessibility, Access::Allowed);
    world.wish(Wish::SeePermissions).await;
    assert_eq!(world.diary.read(), ["Idle", "No problem any more"]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_talk_keys_and_what_came_of_a_question_stand_in_it() {
    let world = World::ready().await;
    world.diary.read();
    world.wish(Wish::Talk(true)).await;
    world.speak(&[1]).await;
    world.let_go().await;
    assert_eq!(
        world.diary.read(),
        [
            "The talk keys are down",
            "The talk keys are up",
            "The microphone closes"
        ]
    );
    talks(&world, false).await;
    world
        .say("error", json!({"code": "audio", "message": "No speech"}))
        .await;
    assert_eq!(world.diary.read(), ["Nobody talks any more", "Error: audio"]);

    let ask = async |by_itself: bool| {
        let about = json!({"confirm_id": "q", "summary": "Press Send", "countdown_s": 60.0, "by_itself": by_itself});
        world.say("confirm.request", about).await;
    };
    ask(false).await;
    world.touch(Touch::Yes).await;
    ask(false).await;
    world.escape(None).await;
    ask(true).await;
    sleep(Duration::from_secs(4)).await;
    settle().await;
    ask(true).await;
    world.label("Working").await;
    assert_eq!(
        world.diary.read(),
        [
            "Asks before it goes on",
            "It may go on",
            "Asks before it goes on",
            "It may not go on",
            "Says what comes, and waits a moment",
            "It may go on",
            "Says what comes, and waits a moment",
            "Nobody waits for the answer any more",
            "Works",
        ]
    );
}

#[tokio::test(flavor = "local")]
async fn who_answers_with_a_card_is_not_silent() {
    let world = World::ready().await;
    world.see().await;
    world.diary.read();
    assert!(world.line("answer \"On **Monday**.\"").await);
    words(&world, "agent", "").await;
    assert_eq!(
        world.diary.read(),
        ["The model shows something", "The model is through"]
    );
    let failed = json!({"code": "failed", "message": "It is gone.", "tried": ["Look for it"]});
    world.say("error", failed).await;
    words(&world, "agent", "").await;
    assert_eq!(
        world.diary.read(),
        ["Did not work: failed. Things tried: 1", "The model is through"]
    );
}

/// Whoever says, writes or shows something here says a word of its own.
#[tokio::test(flavor = "local", start_paused = true)]
async fn no_word_of_anybody_stands_in_it() {
    let mut world = World::live();
    world.settings.words = vec!["aubergine".into()];
    let mut signed_out = provider("claude-code", Some("bassoon"));
    signed_out.name = "Claude".into();
    world.brains.providers.replace(vec![signed_out]);
    world.start();
    settle().await;
    world.brains.providers.replace(vec![provider("claude-code", None)]);
    sleep(Duration::from_secs(11)).await;
    world.speak(&[1]).await;
    lives(&world).await;

    talks(&world, true).await;
    so_far(&world, "user", "cinnamon").await;
    talks(&world, false).await;
    words(&world, "user", "cinnamon dulcimer").await;
    world.task(1, "active", "espresso").await;
    world.see().await;
    assert!(world.line("type \"flamingo\"").await);
    assert!(world.line("answer \"gondola\"").await);
    world.say("say", json!({"text": "hibiscus"})).await;
    words(&world, "agent", "iguana").await;
    let question = json!({"confirm_id": "q", "summary": "jasmine", "countdown_s": 60.0});
    world.say("confirm.request", question).await;
    world.touch(Touch::No).await;
    world.touch(Touch::Copy("kumquat".into())).await;
    let blocked = json!({"cmd_id": "c1", "outcome": "block", "reason": "lavender"});
    world.say("computer.safety.finished", blocked).await;
    let task = json!({"task_id": 1, "state": "done", "title": "espresso", "notes": ["mandolin"], "origin": "user"});
    world.say("task.updated", task).await;
    world.say("error", json!({"code": "audio", "message": "nutmeg"})).await;
    let failed = json!({"code": "failed", "message": "ocarina", "tried": ["pistachio", "saffron"]});
    world.say("error", failed).await;
    words(&world, "agent", "").await;
    world.say("live.state", json!({"on": false, "error": "origami"})).await;
    world.wish(Wish::Ask("paprika".into())).await;
    world.wish(Wish::Rehearse("quince".into())).await;
    world.brain().refuse("rhubarb");
    settle().await;

    let diary = world.diary.read();
    for told in [
        "Problem: Claude is not ready",
        "Heard 8 letters so far",
        "Heard 17 letters",
        "The model shows something",
        "The model writes 8 letters",
        "The model writes 6 letters",
        "Asks before it goes on",
        "It may not go on",
        "Error: audio",
        "Did not work: failed. Things tried: 2",
        "The model is through",
        "Problem: Live stopped",
        "Problem: Freefall stopped",
    ] {
        assert!(diary.iter().any(|line| line == told), "{told}: {diary:#?}");
    }
    let diary = diary.join("\n").to_lowercase();
    for word in [
        "aubergine",
        "bassoon",
        "cinnamon",
        "dulcimer",
        "espresso",
        "flamingo",
        "gondola",
        "hibiscus",
        "iguana",
        "jasmine",
        "kumquat",
        "lavender",
        "mandolin",
        "nutmeg",
        "ocarina",
        "origami",
        "paprika",
        "pistachio",
        "quince",
        "rhubarb",
        "saffron",
    ] {
        assert!(!diary.contains(word), "{word} is in it");
    }
}

#[tokio::test(flavor = "local")]
async fn delete_all_takes_it_too() {
    let world = World::ready().await;
    talks(&world, true).await;
    world.wish(Wish::Forget).await;
    assert_eq!(world.diary.read(), <[&str; 0]>::default());
    talks(&world, false).await;
    assert_eq!(world.diary.read(), ["Nobody talks any more"]);
    world.diary.is_stuck.set(true);
    world.wish(Wish::Forget).await;
    let says = world.scene().bubble.expect("it says so");
    assert!(says.contains("cannot delete the diary: permission denied"), "{says}");
}
