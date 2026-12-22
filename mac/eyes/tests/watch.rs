//! How watching begins and ends, on a desk that the test plays: nothing here
//! records a screen.
#![cfg(target_os = "macos")]

use std::sync::Arc;

use freefall_eyes::{Eyes, Options, Seen, Sight, watch};
use freefall_system::OwnWindows;
use freefall_system::testing::FakeDesk;
use tokio::sync::mpsc::UnboundedReceiver;

fn look_at(sight: Sight, desk: &Arc<FakeDesk>) -> (Eyes, UnboundedReceiver<Seen>) {
    let nobody_acts = Box::new(|| None);
    watch(
        sight,
        Options::default(),
        desk.clone(),
        OwnWindows::default(),
        nobody_acts,
    )
}

#[test]
fn what_goes_wrong_is_the_last_that_is_told() {
    let desk = Arc::new(FakeDesk::new());
    let no_such_display = Sight::Screen(Some(9));
    let (_eyes, mut seen) = look_at(no_such_display, &desk);
    let Some(Seen::Lost { why, again }) = seen.blocking_recv() else {
        panic!("it cannot be seen")
    };
    assert_eq!((&*why, again), ("Screen capture failed. Try reconnecting.", true));
    assert!(seen.blocking_recv().is_none());
}

#[test]
fn it_ends_when_nobody_wants_to_see_it_any_more() {
    let desk = Arc::new(FakeDesk::new());
    desk.open_app(42, "Mail", "com.example.mail");
    let mail = || look_at(Sight::App("Mail".into()), &desk);
    let (eyes, mut seen) = mail();
    drop(eyes);
    assert!(seen.blocking_recv().is_none(), "it still waits for a window");

    let (eyes, seen) = mail();
    eyes.close();
    assert!(seen.is_closed() && seen.is_empty());
}
