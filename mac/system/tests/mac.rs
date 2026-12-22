//! The real desk, with what every Mac that somebody uses has on it: a screen,
//! the Dock, and permission for this test to use accessibility.
#![cfg(target_os = "macos")]

use std::time::Instant;

use freefall_system::{Desk, Mac, Process};

const NEEDS_A_MAC: &str = "run it from a terminal that may use accessibility";

#[test]
#[ignore = "needs a Mac somebody is using"]
fn the_desk_is_this_one() {
    let desk: &dyn Desk = &Mac;
    let displays = desk.displays();
    let main = displays.first().expect("a screen");
    assert_eq!((main.area.x, main.area.y), (0.0, 0.0));
    assert!(main.scale >= 1.0 && main.area.w > 0.0);
    assert!(desk.display_at(desk.pointer()).is_some());

    let me = std::process::id() as i32;
    assert_eq!(desk.process(me), Process::of(me));
    let front = desk.front().expect("an app in front");
    assert_eq!(desk.app(&front.name).unwrap().name, front.name);
    let windows = desk.windows();
    assert!(windows.iter().any(|window| window.layer > 0), "the menu bar");
    assert!(windows.iter().all(|window| window.id != 0 && window.pid > 0));
}

/// It answers no process that has nothing to do with windows, as a test has
/// not before it asks for them. Any app has.
#[test]
#[ignore = "needs a Mac somebody is using"]
fn the_system_says_who_gets_the_keys() {
    let desk: &dyn Desk = &Mac;
    assert!(!desk.windows().is_empty());
    let typing = desk.typing().expect(NEEDS_A_MAC).expect("an app with the keys");
    assert!(desk.apps().iter().any(|app| app.pid == typing));
}

#[test]
#[ignore = "needs a Mac somebody is using"]
fn accessibility_reads_an_app_in_one_message_to_it() {
    let desk: &dyn Desk = &Mac;
    let dock = desk.app("com.apple.dock").expect("the Dock").pid;
    let app = desk.elements(dock);
    assert_eq!(app.pid(), dock);
    assert_eq!(app.facts().expect(NEEDS_A_MAC).role, "AXApplication");

    let list = app.children().into_iter().next().expect(NEEDS_A_MAC);
    assert!(list.parent().unwrap().is(&*app) && !list.is(&*app));
    let items = list.children();
    assert!(!items.is_empty());
    let icon = items.iter().find(|item| item.can("AXPress")).unwrap();
    let area = icon.facts().unwrap().area.unwrap();
    assert!(app.at(area.center()).is_some());
    assert!(!icon.can_set("AXRole"));

    // Ten questions in one message cost about what one does.
    let time = |ask: &dyn Fn()| {
        let started = Instant::now();
        (0..200).for_each(|_| ask());
        started.elapsed() / 200
    };
    let one = time(&|| drop(icon.text("AXRole")));
    let facts = time(&|| drop(icon.facts()));
    println!("one attribute {one:?}, all facts {facts:?}");
    assert!(facts < one * 5);
}

#[test]
#[ignore = "needs a Mac somebody is using"]
fn an_app_that_is_not_there_answers_nothing() {
    let nobody = Mac.elements(-5);
    assert_eq!(nobody.facts(), None);
    assert!(nobody.actions().is_empty() && !nobody.perform("AXPress"));
}
