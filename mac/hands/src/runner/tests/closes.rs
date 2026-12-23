//! Closing a tab, a window or an app, and what an app does instead.

use std::thread;

use super::tab::{bar, has, window};
use super::*;

const TERMINAL: &str = "com.apple.Terminal";
/// The keys that go down and up again for one of them.
const EVENTS: usize = 4;

fn cmd(key: &'static str) -> Action {
    Action::Press(vec!["cmd", key])
}

/// So long after its keys, this happens in the app.
fn then(world: &World, after: Duration, happens: impl FnOnce(&FakeDesk) + Send + 'static) {
    let desk = world.desk.clone();
    let mut happens = Some(happens);
    world.sent.after(EVENTS, move || {
        let (desk, happens) = (desk.clone(), happens.take().expect("once"));
        thread::spawn(move || {
            thread::sleep(after);
            happens(&desk);
        });
    });
}

const SOON: Duration = Duration::from_millis(80);

/// Notes is in front, with these tabs in its window.
fn with_tabs(world: &World, names: &[&str]) -> Arc<FakeElement> {
    let window = match names {
        [] => window("Notes", &[]),
        names => window("Notes", &[bar(names, 0).0]),
    };
    has(world, NOTES, std::slice::from_ref(&window));
    window
}

fn tabs_of(window: &Arc<FakeElement>) -> usize {
    let window: Handle = window.clone();
    crate::tabs::tabs_in(&window, Instant::now() + Duration::from_secs(60)).len()
}

/// It hangs on a window, and waits.
fn question() -> Arc<FakeElement> {
    FakeElement::new("AXSheet").around(&[FakeElement::new("AXButton").titled("Cancel")])
}

#[test]
fn a_tab_has_closed_once_its_bar_has_one_less() {
    let mut world = world();
    let shown = with_tabs(&world, &["Inbox", "Search", "News"]);
    let drive = everywhere(Mode::Drive);
    // The second goes out when the first is through, so none is dropped.
    for left in [&["Inbox", "News"][..], &["News"]] {
        let closes = shown.clone();
        then(&world, SOON, move |_| {
            let _ = closes.around(&[bar(left, 0).0]);
        });
        let began = Instant::now();
        let done = world.act(cmd("w"), &drive).unwrap();
        assert_eq!(tabs_of(&shown), left.len());
        assert!(done.at > began, "no picture of before shows it");
    }
}

#[test]
fn what_is_still_there_is_not_closed() {
    let mut world = world();
    let _window = with_tabs(&world, &["Inbox", "Search"]);
    let refused = world.run(Order::Act(cmd("w")), &everywhere(Mode::Drive)).unwrap_err();
    assert_eq!(refused.error, "not_closed");
    assert!(refused.at.is_some(), "the keys went out");
}

#[test]
fn an_app_that_asks_first_has_closed_nothing() {
    for (keys, names) in [("w", &["Inbox", "Search"][..]), ("w", &[]), ("q", &["Inbox"])] {
        let mut world = world();
        let shown = with_tabs(&world, names);
        then(&world, SOON, move |_| {
            let mut inside: Vec<_> = vec![question()];
            inside.extend((!names.is_empty()).then(|| bar(names, 0).0));
            let _ = shown.around(&inside);
        });
        assert_eq!(
            world.act(cmd(keys), &everywhere(Mode::Drive)),
            Err("asks_first"),
            "{keys} {names:?}"
        );
    }
}

/// In a window of its own, as most apps for the terminal have it.
#[test]
fn a_question_can_be_the_front_window() {
    let mut world = world();
    let shown = with_tabs(&world, &["Inbox", "Search"]);
    let desk = world.desk.clone();
    then(&world, SOON, move |_| {
        let dialog = window("Close?", &[]).with("AXSubrole", Attribute::Text("AXDialog".into()));
        let app = FakeElement::new("AXApplication")
            .of(NOTES)
            .around(&[dialog.clone(), shown]);
        desk.describe(NOTES, app.with("AXFocusedWindow", Attribute::Element(dialog)));
    });
    assert_eq!(world.act(cmd("w"), &everywhere(Mode::Drive)), Err("asks_first"));
}

#[test]
fn a_question_from_before_is_none_about_the_keys() {
    let mut world = world();
    let shown = with_tabs(&world, &[]);
    let _ = shown.around(&[question(), bar(&["Inbox", "Search"], 0).0]);
    assert_eq!(world.act(cmd("w"), &everywhere(Mode::Drive)), Err("not_closed"));
}

#[test]
fn a_window_that_nobody_sees_any_more_has_closed() {
    for names in [&[][..], &["Inbox", "Search"]] {
        let mut world = world();
        let _window = with_tabs(&world, names);
        then(&world, SOON, |desk| desk.close_window(1));
        let began = Instant::now();
        let done = world.act(cmd("w"), &everywhere(Mode::Drive)).unwrap();
        assert!(done.at > began);
        assert!(world.desk.windows().iter().all(|window| window.id != 1));
    }
}

/// An editor closes a file: its window stays, and has the name of the next one.
#[test]
fn a_window_without_tabs_may_have_closed_something_in_it() {
    let mut world = world();
    let shown = with_tabs(&world, &[]);
    assert!(
        world.act(cmd("w"), &everywhere(Mode::Drive)).is_ok(),
        "only the picture can tell"
    );
    let renamed = shown.clone();
    then(&world, SOON, move |_| drop(renamed.titled("main.rs")));
    let began = Instant::now();
    let done = world.act(cmd("w"), &everywhere(Mode::Drive)).unwrap();
    assert!(done.at > began);
    assert_eq!((shown as Handle).text("AXTitle").as_deref(), Some("main.rs"));
}

/// Its bar comes with the second tab, and what runs in it changes its name.
#[test]
fn a_terminal_without_a_bar_has_one_tab() {
    let mut world = world();
    world.desk.quit(NOTES);
    world.desk.open_app(NOTES, "Terminal", TERMINAL);
    world.desk.open_window(1, NOTES, Rect::new(100.0, 100.0, 400.0, 300.0));
    let shown = with_tabs(&world, &[]);
    then(&world, SOON, move |_| drop(shown.titled("◑ Notes")));
    assert_eq!(world.act(cmd("w"), &everywhere(Mode::Drive)), Err("not_closed"));
}

#[test]
fn an_app_has_quit_when_nothing_of_it_is_there() {
    let mut world = world();
    let _window = with_tabs(&world, &["Inbox"]);
    world.desk.open_window(3, NOTES, WINDOW);
    let drive = everywhere(Mode::Drive);
    then(&world, SOON, |desk| desk.close_window(3));
    assert_eq!(world.act(cmd("q"), &drive), Err("not_closed"), "one of its windows is");
    then(&world, SOON, |desk| desk.quit(NOTES));
    assert!(world.act(cmd("q"), &drive).is_ok());
    assert!(world.desk.process(NOTES).is_none());
}

#[test]
fn in_an_app_behind_it_is_the_same() {
    let mut world = world();
    let shown = with_tabs(&world, &["Inbox", "Search"]);
    world.show_chat();
    let background = only_notes(Mode::Background);
    assert_eq!(world.act(cmd("w"), &background), Err("not_closed"));
    let closes = shown.clone();
    then(&world, SOON, move |_| drop(closes.around(&[bar(&["Inbox"], 0).0])));
    assert!(world.act(cmd("w"), &background).is_ok());
    assert_eq!(tabs_of(&shown), 1);
}

#[test]
fn nobody_waits_for_other_keys_or_where_nothing_is_open() {
    let mut world = world();
    let shown = with_tabs(&world, &["Inbox", "Search"]);
    let drive = everywhere(Mode::Drive);
    assert!(world.act(cmd("t"), &drive).is_ok());
    assert_eq!(shown.reads(), 0);
    assert!(world.act(cmd("w"), &everywhere(Mode::DryRun)).is_ok());
    world.desk.close_window(1);
    assert!(world.act(cmd("w"), &drive).is_ok());
    // Its own windows it closes itself.
    world.desk.open_app(own(), "Freefall", "org.example.freefall");
    world.desk.open_window(4, own(), WINDOW);
    world.frames.have(crate::frames::Focus::Window);
    assert!(world.act(cmd("w"), &drive).is_ok());
    assert_eq!(shown.reads(), 0);
}

#[test]
fn after_a_stop_nobody_asks_any_more() {
    let mut world = world();
    let _window = with_tabs(&world, &["Inbox", "Search"]);
    let brake = world.brake.clone();
    then(&world, SOON, move |_| brake.pull());
    assert!(world.act(cmd("w"), &everywhere(Mode::Drive)).is_ok());
}
