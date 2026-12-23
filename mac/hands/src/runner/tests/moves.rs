//! Dragging a tab to another place in its bar, and what an app does instead.

use super::tab::{bar, has, window};
use super::*;

/// What goes out for a drag over a whole tab.
const EVENTS: usize = 13;
const SOON: Duration = Duration::from_millis(80);
const WIDE: f64 = 100.0;
const NAMES: [&str; 4] = ["Inbox", "Search", "News", "Drafts"];

/// The middle of a tab, from 0.
fn tab(nth: usize) -> Point {
    Point::new(100.0 + WIDE * (nth as f64 + 0.5), 110.0)
}

fn drag(from: usize, to: usize) -> Action {
    Action::Drag {
        from: tab(from),
        to: tab(to),
    }
}

fn tabs(names: &[&str]) -> Arc<FakeElement> {
    let (bar, tabs) = bar(names, 0);
    for (i, tab) in tabs.into_iter().enumerate() {
        let _ = tab.placed(Rect::new(100.0 + WIDE * i as f64, 100.0, WIDE, 28.0));
    }
    bar
}

/// Notes has these tabs in its window, and then those, soon after the button is
/// up.
fn notes(names: &[&str], then: &'static [&'static str]) -> World {
    let world = world();
    let shown = window("Notes", &[tabs(names)]);
    has(&world, NOTES, std::slice::from_ref(&shown));
    world.later(EVENTS, SOON, move |_| drop(shown.around(&[tabs(then)])));
    world
}

#[test]
fn a_tab_has_moved_once_it_is_where_it_was_dropped() {
    for mode in [Mode::Drive, Mode::Background] {
        for (drag, then) in [
            (drag(0, 3), &["Search", "News", "Drafts", "Inbox"]),
            (drag(3, 1), &["Inbox", "Drafts", "Search", "News"]),
            (drag(1, 2), &["Inbox", "News", "Search", "Drafts"]),
            // What runs in it goes on and changes its name.
            (drag(0, 1), &["Search", "◑ Inbox", "News", "✳ Drafts"]),
        ] {
            let mut world = notes(&NAMES, then);
            let began = Instant::now();
            let done = world.act(drag, &only_notes(mode)).unwrap();
            assert!(done.at > began + SOON, "no picture of before shows it");
        }
    }
}

#[test]
fn a_tab_that_is_elsewhere_has_not_moved_there() {
    for (then, why) in [
        (&NAMES, "it is where it was"),
        (&["Inbox", "News", "Drafts", "Search"], "the one beside it was taken"),
        (&["Search", "News", "Inbox", "Drafts"], "it stopped on the way"),
    ] {
        let mut world = notes(&NAMES, then);
        let moved = world.act(drag(0, 3), &everywhere(Mode::Drive));
        assert_eq!(moved, Err("not_moved"), "{why}");
    }
}

#[test]
fn what_no_name_can_tell_is_left_to_the_picture() {
    let drive = everywhere(Mode::Drive);
    let same = ["zsh", "zsh", "News", "Drafts"];
    assert!(
        notes(&same, &["zsh", "zsh", "News", "Drafts"])
            .act(drag(0, 3), &drive)
            .is_ok()
    );
    // It has a window of its own now.
    assert!(
        notes(&NAMES, &["Search", "News", "Drafts"])
            .act(drag(0, 3), &drive)
            .is_ok()
    );
}

#[test]
fn nobody_waits_for_a_drag_of_something_else() {
    let below = |tab: Point| Point::new(tab.x, 300.0);
    for (from, to) in [
        (below(tab(0)), below(tab(3))),
        (below(tab(0)), tab(3)),
        // In the tab itself.
        (Point::new(105.0, 110.0), Point::new(195.0, 110.0)),
    ] {
        let mut world = notes(&NAMES, &NAMES);
        let done = world.act(Action::Drag { from, to }, &everywhere(Mode::Drive));
        assert!(done.is_ok(), "{from:?} {done:?}");
    }
}

#[test]
fn after_a_stop_nobody_asks_where_it_is() {
    let mut world = notes(&NAMES, &NAMES);
    let brake = world.brake.clone();
    world.later(EVENTS, SOON, move |_| brake.pull());
    assert!(world.act(drag(0, 3), &everywhere(Mode::Drive)).is_ok());
}
