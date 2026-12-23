//! Freefall's own windows, when they are in the way of what the agent sees.

use std::sync::Mutex;

use super::*;
use crate::frames::Focus;

const SETTINGS: u32 = 20;
/// Over a part of the window of Notes, and beside it.
const OVER: Rect = Rect::new(120.0, 120.0, 100.0, 400.0);
/// In the window of Notes, and nothing else is there.
const BESIDE: Point = Point::new(300.0, 300.0);
/// The settings are there, and only the desktop under them.
const BARE: Point = Point::new(150.0, 500.0);

/// The settings are open over Notes and have the keys. They go behind the other
/// windows when they are told to, and Notes comes to the front when it opens.
fn world() -> World {
    let world = super::world();
    world.desk.open_app(own(), "Freefall", "org.example.freefall");
    world.desk.open_window(SETTINGS, own(), OVER);
    world.frames.have(Focus::Window);
    let desk = world.desk.clone();
    world.frames.then(move || desk.send_back(own()));
    let desk = world.desk.clone();
    world.mac.then(move || desk.bring_forward(NOTES));
    world
}

impl World {
    /// Who is in front when the next thing goes out.
    fn receiver(&self) -> Arc<Mutex<Option<i32>>> {
        let (desk, receiver) = (self.desk.clone(), Arc::new(Mutex::new(None)));
        let seen = receiver.clone();
        let note = move || *seen.lock().unwrap() = desk.front().map(|app| app.pid);
        self.sent.after(1, note);
        receiver
    }

    /// Nothing has moved, and nobody was asked to.
    fn is_as_it_was(&self) -> bool {
        self.frames.stepped() == 0 && self.mac.opened().is_empty() && self.front() == Some(own())
    }
}

fn press(keys: &'static str) -> Action {
    Action::Press(names(keys))
}

fn drag(from: Point, to: Point) -> Action {
    Action::Drag { from, to }
}

fn turn(at: Point) -> Action {
    let (by, reach) = ((0.0, 40.0), None);
    Action::Scroll { at, by, reach }
}

#[test]
fn what_is_typed_goes_to_the_app_under_our_window() {
    for action in [text("Hi"), press("return"), press("cmd t"), Action::Hold("a")] {
        let mut world = world();
        let receiver = world.receiver();
        let done = world.act(action.clone(), &everywhere(Mode::Drive)).unwrap();
        assert!(done.stepped_aside, "{action:?}");
        assert_eq!(*receiver.lock().unwrap(), Some(NOTES), "{action:?}");
        assert!(world.sent.sent().iter().all(|(_, to)| *to == To::System));
        assert_eq!(world.frames.stepped(), 1);
        let notes = Opening::Place(Place::App("/Applications/Notes.app".into()));
        assert_eq!(world.mac.opened(), [(notes, true)]);
        // It says so once.
        let next = world.act(action, &everywhere(Mode::Drive)).unwrap();
        assert!(!next.stepped_aside && world.frames.stepped() == 0);
    }
}

/// So does a text for a card of ours, or for the box of the menu.
#[test]
fn what_the_user_writes_in_a_field_of_ours_stays_there() {
    for focus in [Focus::Field, Focus::Elsewhere] {
        let mut world = world();
        world.frames.have(focus);
        let done = world.act(text("Hi"), &everywhere(Mode::Drive)).unwrap();
        assert!(!done.stepped_aside && world.is_as_it_was(), "{focus:?}");
        assert_eq!(world.sent.sent(), [(Input::Text("Hi".into()), To::System)]);
    }
}

/// A search over all apps, for example. On some Macs nobody says that it has
/// them, and then our window does not have them either.
#[test]
fn a_panel_of_another_app_over_ours_keeps_its_keys() {
    for (typing, focus) in [
        (Ok(Some(CHAT)), Focus::Window),
        (Err(Unanswered::NoReply), Focus::Nothing),
    ] {
        let mut world = world();
        world.desk.say_who_types(typing);
        world.frames.have(focus);
        assert!(world.act(text("Hi"), &everywhere(Mode::Drive)).is_ok());
        assert!(world.is_as_it_was(), "{focus:?}");
    }
}

/// Freefall may stay in front when its last window is closed.
#[test]
fn what_is_typed_is_not_lost_where_our_window_was() {
    let mut world = world();
    world.desk.close_window(SETTINGS);
    world.frames.have(Focus::Nothing);
    world.desk.say_who_types(Ok(Some(own())));
    let desk = world.desk.clone();
    world.mac.then(move || {
        desk.bring_forward(NOTES);
        desk.say_who_types(Ok(Some(NOTES)));
    });
    let receiver = world.receiver();
    assert!(world.act(text("Hi"), &everywhere(Mode::Drive)).unwrap().stepped_aside);
    assert_eq!(*receiver.lock().unwrap(), Some(NOTES));
}

#[test]
fn nothing_is_typed_when_no_app_comes_forward() {
    let nobody_is_there: fn(&World) = |world| world.desk.close_window(1);
    let it_does_not_come: fn(&World) = |world| world.mac.then(|| {});
    for (change, stepped) in [(nobody_is_there, 0), (it_does_not_come, 1)] {
        let mut world = world();
        change(&world);
        world.runner.held.note(&Input::KeyDown("shift"), To::System);
        let refused = world.run(Order::Act(text("Hi")), &everywhere(Mode::Drive)).unwrap_err();
        assert_eq!(
            refused,
            Refusal::saying(NotDone::TargetNotFront, super::super::aside::IN_THE_WAY)
        );
        assert_eq!(
            world.sent.sent(),
            [(Input::KeyUp("shift"), To::System)],
            "and nothing stays down"
        );
        assert_eq!(world.frames.stepped(), stepped);
    }
}

/// The Mac may take a moment to give an app the keys that is in front already.
#[test]
fn nothing_is_typed_before_the_app_has_the_keys() {
    let mut world = world();
    world.desk.say_who_types(Ok(Some(own())));
    let gives = Arc::new(Mutex::new(None));
    let (desk, given) = (world.desk.clone(), gives.clone());
    world.mac.then(move || {
        desk.bring_forward(NOTES);
        let (desk, given) = (desk.clone(), given.clone());
        std::thread::spawn(move || {
            std::thread::sleep(3 * LOOK);
            *given.lock().unwrap() = Some(Instant::now());
            desk.say_who_types(Ok(Some(NOTES)));
        });
    });
    let done = world.act(text("Hi"), &everywhere(Mode::Drive)).unwrap();
    assert!(done.at >= gives.lock().unwrap().expect("it had them first"));
}

/// The user means the window that they see, and the agent does not know of it.
#[test]
fn what_closes_or_quits_goes_to_what_is_really_in_front() {
    let hold_cmd = || Action::Hold("cmd");
    for line in [
        &[press("cmd w")][..],
        &[press("cmd q")],
        &[press("cmd option w")],
        &[hold_cmd(), press("w")],
    ] {
        let mut world = world();
        for action in line {
            let done = world.act(action.clone(), &everywhere(Mode::Drive)).unwrap();
            assert!(!done.stepped_aside, "{line:?}");
        }
        assert!(world.is_as_it_was(), "{line:?}");
        assert!(world.sent.sent().len() > 2, "{line:?}");
    }
}

#[test]
fn what_is_for_the_mac_or_never_sent_moves_nothing() {
    for (keys, done) in [
        ("cmd space", Ok(())),
        ("cmd tab", Ok(())),
        ("volumeup", Ok(())),
        ("cmd shift 3", Ok(())),
        ("control cmd q", Err("bad_command")),
        ("cmd option escape", Err("bad_command")),
    ] {
        let mut world = world();
        let came = world.act(press(keys), &everywhere(Mode::Drive));
        assert_eq!(came.map(|done| assert!(!done.stepped_aside)), done, "{keys}");
        assert!(world.is_as_it_was(), "{keys}");
    }
}

#[test]
fn a_place_that_our_window_covers_is_free_before_anything_lands_there() {
    for action in [
        click(INSIDE),
        drag(INSIDE, BESIDE),
        drag(BESIDE, INSIDE),
        turn(INSIDE),
        Action::HoldMouse(Button::Left),
    ] {
        let mut world = world();
        world.desk.point(INSIDE);
        let receiver = world.receiver();
        let done = world.act(action.clone(), &everywhere(Mode::Drive)).unwrap();
        assert!(done.stepped_aside, "{action:?}");
        assert_eq!(*receiver.lock().unwrap(), Some(NOTES), "a click does more than wake it");
        assert_eq!(world.desk.hit(INSIDE), Some(1), "{action:?}");
        assert_eq!(world.frames.stepped(), 1);
    }
}

#[test]
fn a_place_beside_our_window_moves_nothing() {
    let mut world = world();
    for action in [click(BESIDE), turn(BESIDE), drag(BESIDE, OUTSIDE), Action::Move(INSIDE)] {
        let done = world.act(action.clone(), &everywhere(Mode::Drive)).unwrap();
        assert!(!done.stepped_aside && world.is_as_it_was(), "{action:?}");
    }
}

/// Its picture has a page there, and the wheel turns over the middle of that.
#[test]
fn a_scroll_that_turns_elsewhere_than_the_line_said_does_not_turn_over_our_window() {
    let mut world = world();
    let area = FakeElement::new("AXScrollArea").placed(Rect::new(110.0, 200.0, 100.0, 180.0));
    let window = FakeElement::new("AXWindow").placed(Rect::new(100.0, 100.0, 400.0, 300.0));
    world.show(&[window.around(&[area])]);
    let done = world.act(scroll(BESIDE, Reach::Pages(1.0)), &everywhere(Mode::Drive));
    assert!(done.unwrap().stepped_aside);
    assert_eq!(world.turned().unwrap().0, Point::new(160.0, 290.0));
}

/// It lies over them all the same.
#[test]
fn our_window_goes_behind_also_when_another_app_is_in_front() {
    let mut world = world();
    world.desk.bring_forward(CHAT);
    let done = world.act(click(INSIDE), &everywhere(Mode::Drive)).unwrap();
    assert!(done.stepped_aside && world.mac.opened().is_empty());
    assert_eq!((world.front(), world.desk.hit(INSIDE)), (Some(CHAT), Some(1)));
}

/// Behind all others it is still over the desktop.
#[test]
fn nothing_lands_on_our_window() {
    let it_stays: fn(&World) = |world| world.frames.then(|| {});
    for (change, at, stepped) in [(None, BARE, 0), (Some(it_stays), INSIDE, 1)] {
        let mut world = world();
        change.into_iter().for_each(|change| change(&world));
        let came = world.act(click(at), &everywhere(Mode::Drive));
        assert_eq!(came, Err("target_not_front"));
        assert!(world.sent.sent().is_empty() && world.mac.opened().is_empty());
        assert_eq!(world.frames.stepped(), stepped);
    }
}

/// The companion, an answer, the box of the menu.
#[test]
fn what_we_show_over_the_screen_stays() {
    let mut world = super::world();
    world.show_answer();
    let done = world.act(click(INSIDE), &everywhere(Mode::Drive)).unwrap();
    assert!(!done.stepped_aside && world.frames.stepped() == 0);
}

#[test]
fn who_sees_our_windows_means_them() {
    let sees_all = Scope {
        sees_itself: true,
        ..everywhere(Mode::Drive)
    };
    let mut world = world();
    for action in [text("Hi"), press("return"), click(INSIDE), turn(INSIDE)] {
        assert!(!world.act(action, &sees_all).unwrap().stepped_aside);
        assert!(world.is_as_it_was());
    }
}

#[test]
fn where_the_hands_do_not_act_in_front_nothing_moves() {
    for mode in [Mode::DryRun, Mode::Guide, Mode::Background] {
        let mut world = world();
        for action in [text("Hi"), press("return"), click(INSIDE)] {
            let stepped = world.act(action, &everywhere(mode)).map(|done| done.stepped_aside);
            assert_ne!(stepped, Ok(true), "{mode:?}");
            let sent = world
                .runner
                .run_to_send(&RETURN(), &everywhere(mode), &world.brake.ticket());
            assert_ne!(sent.map(|done| done.stepped_aside), Ok(true));
        }
        assert!(world.is_as_it_was(), "{mode:?}");
    }
}

#[test]
fn with_one_app_only_that_one_comes_forward() {
    let drive = only_notes(Mode::Drive);
    let mut world = world();
    assert!(world.act(text("Hi"), &drive).unwrap().stepped_aside);
    assert_eq!(world.sent.sent(), [(Input::Text("Hi".into()), To::Process(NOTES))]);
    let mut world = self::world();
    assert!(world.act(click(INSIDE), &drive).unwrap().stepped_aside);

    // Another one lies between them.
    let mut world = self::world();
    world
        .desk
        .open_window(CHATS, CHAT, Rect::new(100.0, 100.0, 100.0, 300.0));
    world.desk.open_window(SETTINGS + 1, own(), OVER);
    assert_eq!(world.act(text("Hi"), &drive), Err("target_not_front"));
    assert!(world.is_as_it_was());
    assert_eq!(world.act(click(INSIDE), &drive), Err("off_target_window"));
    assert!(world.mac.opened().is_empty() && world.sent.sent().is_empty());
}

/// Also a line about an element, which presses it with the mouse when the app
/// does not do it when asked.
#[test]
fn an_element_under_our_window_is_pressed() {
    let mut world = world();
    let area = Rect::new(140.0, 140.0, 20.0, 20.0);
    let button = FakeElement::new("AXButton").of(NOTES).placed(area);
    let done = world.run(using(use_of(&button, Deed::Press)), &only_notes(Mode::Drive));
    assert!(done.unwrap().stepped_aside);
}

/// Not in one of ours, which would keep it.
#[test]
fn what_was_to_be_sent_is_looked_for_in_the_app_under_our_window() {
    for (order, then, done) in [
        (RETURN(), "", Ok(())),
        (RETURN(), "Hi\n", Err("still_there")),
        (Order::Act(click(INSIDE)), "", Ok(())),
        (Order::Act(click(INSIDE)), "Hi", Err("still_there")),
        (Order::Act(text("Hi\n")), "Hi\n", Err("still_there")),
    ] {
        let (mut world, field) = (world(), field().holding("Hi"));
        world.show(std::slice::from_ref(&field));
        let (events, then) = says(&field, then);
        world.sent.after(events, then);
        let sent = world
            .runner
            .run_to_send(&order, &everywhere(Mode::Drive), &world.brake.ticket());
        let sent = code(sent).map(|done| assert!(done.stepped_aside));
        assert_eq!(sent, done);
        assert_eq!(world.frames.stepped(), 1);
    }
}

#[test]
fn after_a_stop_nobody_waits_for_the_app() {
    let mut world = world();
    let brake = world.brake.clone();
    world.mac.then(move || brake.pull());
    assert_eq!(world.act(text("Hi"), &everywhere(Mode::Drive)), Err("interrupted"));
    assert!(world.sent.sent().is_empty());
    // Before it began nothing moves.
    let mut world = self::world();
    let ticket = world.brake.ticket();
    world.brake.pull();
    let sent = world.runner.run_to_send(&RETURN(), &everywhere(Mode::Drive), &ticket);
    assert_eq!(code(sent), Err("interrupted"));
    assert!(world.is_as_it_was());
}
