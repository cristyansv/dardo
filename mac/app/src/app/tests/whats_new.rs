//! What a newer version brings, for who was here before it.

use freefall_system::testing::FakeElement;
use freefall_system::{Attribute, Handle};

use super::orders::record;
use super::updating::words;
use super::*;
use crate::app::whats_new::ALL_OF_IT;

const TERMINAL: i32 = 40;
const ONE: &str = "Say “one” in any app to go to the first";
const TWO: &str = "Say “two” to go to the second";

/// What they can say, and whether they have. `None`: they see nothing of it.
fn tries(world: &World) -> Option<Vec<(String, bool)>> {
    world.scene().whats_new
}

fn both(one: bool, two: bool) -> Option<Vec<(String, bool)>> {
    Some(vec![(ONE.into(), one), (TWO.into(), two)])
}

/// How much of all that was ever new is nothing new to them the next time.
fn known(world: &World) -> usize {
    Settings::load(&settings_file(&world.places())).known_news
}

/// One is open with so many tabs, and the last of them is on.
fn terminal(world: &World, tabs: usize) {
    let tab = |nth: usize| {
        let tab = FakeElement::new("AXRadioButton").titled("zsh");
        tab.with("AXValue", Attribute::Flag(nth == tabs))
    };
    let all: Vec<_> = (1..=tabs).map(tab).collect();
    let bar = FakeElement::new("AXTabGroup").around(&all);
    let window = FakeElement::new("AXWindow").titled("zsh").around(&[bar]);
    let listed = Attribute::Elements(vec![window.clone() as Handle]);
    let root = FakeElement::new("AXApplication")
        .of(TERMINAL)
        .around(std::slice::from_ref(&window));
    let root = root
        .with("AXWindows", listed)
        .with("AXMainWindow", Attribute::Element(window));
    world.mac.desk.open_app(TERMINAL, "Terminal", "com.apple.Terminal");
    world.mac.desk.describe(TERMINAL, root);
}

#[tokio::test(flavor = "local")]
async fn they_see_it_until_they_have_tried_it() {
    let world = World::hearing().await;
    assert_eq!((tries(&world), known(&world)), (both(false, false), 0));
    assert!(!world.line("tab 2").await, "there is no terminal");
    assert_eq!((tries(&world), known(&world)), (both(false, false), 0));
    terminal(&world, 2);
    assert!(world.line("tab 2").await);
    assert_eq!((tries(&world), known(&world)), (both(false, true), 1));
    assert!(!world.line("tab 3").await);
    assert_eq!(tries(&world), both(false, true));
    terminal(&world, 1);
    assert!(world.line("tab 1").await);
    assert_eq!(tries(&world), both(true, true));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn they_have_tried_it_when_something_waits() {
    let mut world = World::live();
    world.settings.known_news = 1;
    let world = world.hears().await;
    let more = "Ask for something, and for one more thing while I do it";
    let tried = |is_tried| Some(vec![(more.into(), is_tried)]);
    world.label("Working").await;
    let steps = ["Write it to Ana", "Book the court", "Close the page"];
    world.say("plan.updated", json!({"steps": steps, "done": 0})).await;
    assert_eq!((tries(&world), known(&world)), (tried(false), 1), "that is one thing");
    world
        .say("plan.updated", json!({"steps": steps, "done": 0, "added": [1]}))
        .await;
    assert_eq!((tries(&world), known(&world)), (tried(true), 2));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_waits_until_somebody_hears_them() {
    let mut world = World::live();
    world.start();
    world.until(|view| view.doing.is_some()).await;
    assert_eq!(tries(&world), None, "nobody does yet");
    let world = World::hearing().await;
    assert!(tries(&world).is_some());
    world.wish(Wish::Live(false)).await;
    assert_eq!(tries(&world), None, "it is muted");
    world
        .change(|settings| settings.talk = "option+cmd+k".parse().ok())
        .await;
    assert!(tries(&world).is_some(), "they can hold their keys and say it");
    assert_eq!(known(&world), 0);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn who_has_closed_it_never_sees_it_again() {
    let world = World::hearing().await;
    world.touch(Touch::DismissWhatsNew).await;
    assert_eq!((tries(&world), known(&world)), (None, 1));
    let world = World::hearing().await;
    let clear = json!({"cmd_id": "c1", "line": "clear", "frame_seq": 1});
    world.say("computer.commands", json!({"cmds": [clear]})).await;
    assert_eq!((tries(&world), known(&world)), (None, 1), "they said so");
    // It may have been for something else.
    let world = World::hearing().await;
    world.escape(None).await;
    assert_eq!((tries(&world), known(&world)), (None, 0));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn who_knows_all_of_it_sees_nothing() {
    for (welcomed, known_news) in [(true, ALL_OF_IT), (true, 900), (false, 0)] {
        let mut world = World::live();
        (world.settings.welcomed, world.settings.known_news) = (welcomed, known_news);
        let world = world.hears().await;
        assert_eq!(tries(&world), None, "{welcomed} {known_news}");
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_is_in_the_language_that_they_usually_talk() {
    let asked = ["Abre las notas de la reunión", "Envía esto a Ana", "Close this tab"];
    for has_a_record in [false, true] {
        let mut world = World::new();
        if has_a_record {
            world.settings.record = true;
            record(&world, &asked);
        } else {
            world.start();
            world.until(|view| view.doing.is_some()).await;
            for (id, title) in (1..).zip(asked) {
                world.task(id, "active", title).await;
                world.task(id, "done", title).await;
            }
            world.running = None;
        }
        world.settings.live = true;
        world.start();
        world.until(|view| view.doing.is_some()).await;
        world.until(|view| view.orders.is_empty() != has_a_record).await;
        settle().await;
        world.speak(&[1]).await;
        lives(&world).await;
        let first = tries(&world).unwrap().remove(0);
        assert_eq!(first, ("Di «uno» en cualquier app y vas a la primera".into(), false));
        words(&world, "user", "What is the time in the office?").await;
        assert_eq!(tries(&world).unwrap().remove(0), first, "it is one list to its end");
    }
}
