//! What they asked for lately, for whoever looks at it.

use std::path::Path;

use freefall_data::{By, Did, End, Entry, Moment, Record, Times};

use super::*;

/// As the brain tells it.
pub(super) fn over(at: f64, said: &str, ended: &str) -> Value {
    json!({"at": at, "said": said, "by": "voice", "did": [], "ended": ended, "took_ms": 900})
}

fn said(world: &World) -> Vec<String> {
    let orders = world.view().orders;
    orders.iter().map(|order| order.said.clone()).collect()
}

fn is_on_disk(folder: &Path, words: &str) -> bool {
    fs::read_dir(folder).unwrap().any(|file| {
        let file = file.unwrap().path();
        match file.is_dir() {
            true => is_on_disk(&file, words),
            false => String::from_utf8_lossy(&fs::read(&file).unwrap()).contains(words),
        }
    })
}

/// The brain wrote this down before the app began.
pub(super) fn record(world: &World, said: &[&str]) {
    let record = Record::in_folder(&world.data());
    record.keep(true);
    for said in said {
        record.add(Entry {
            at: Moment::now(),
            said: said.to_string(),
            by: By::Voice,
            app: None,
            did: vec![Did::ran("press tab", None, 400)],
            ended: End::Done,
            why: None,
            ms: Times::default(),
            talk_ms: None,
            changed: None,
        });
    }
}

#[tokio::test(flavor = "local")]
async fn what_they_asked_for_is_there_once_it_is_over_and_not_on_the_disk() {
    let world = World::ready().await;
    assert!(!world.view().keeps_anything());
    world.say("order.ended", over(20.0, "next tab", "done")).await;
    world.say("order.ended", over(10.0, "tidy up the desk", "failed")).await;
    world
        .say("order.ended", over(30.0, "and then she said", "silent"))
        .await;
    let as_they_said_them = ["next tab", "tidy up the desk"];
    assert_eq!(said(&world), as_they_said_them);
    // Another session says once more that they want no record.
    world.change(|settings| settings.ask_first = true).await;
    world.after_sessions(1).await;
    assert_eq!(said(&world), as_they_said_them);
    assert!(!is_on_disk(world.home.path(), "tidy up"));
    assert!(world.view().keeps_anything());
    world.wish(Wish::Forget).await;
    assert!(said(&world).is_empty() && !world.view().keeps_anything());
}

#[tokio::test(flavor = "local")]
async fn with_a_record_they_are_there_again_after_a_new_start() {
    let mut world = World::new();
    world.settings.record = true;
    record(&world, &["tidy up the desk", "next tab"]);
    assert!(is_on_disk(world.home.path(), "tidy up"), "a test finds it where it is");
    world.start();
    world.until(|view| view.orders.len() == 2).await;
    world.until(|view| view.doing.is_some()).await;
    let after_these = 9e9;
    world.say("order.ended", over(after_these, "scroll down", "done")).await;
    assert_eq!(said(&world), ["scroll down", "next tab", "tidy up the desk"]);
    world.change(|settings| settings.record = false).await;
    assert!(said(&world).is_empty(), "the record is deleted, and what came from it");
    assert!(!is_on_disk(world.home.path(), "tidy up"));
}

/// One is there, and goes with the first session, which waits for their yes.
#[tokio::test(flavor = "local")]
async fn nobody_reads_a_record_that_they_do_not_want() {
    let mut world = World::new();
    world.settings.agreed = None;
    record(&world, &["tidy up the desk"]);
    world.start();
    world.until(|view| view.asks).await;
    sleep(Duration::from_millis(100)).await;
    settle().await;
    assert!(said(&world).is_empty() && is_on_disk(world.home.path(), "tidy up"));
}
