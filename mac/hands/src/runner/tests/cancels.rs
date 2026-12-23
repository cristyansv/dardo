//! What an app asks in front of the user goes away when they say so. No key goes
//! out where nothing is asked.

use std::slice;

use super::closes::TERMINAL;
use super::tab::window;
use super::*;

/// The keys that go down and up again for one of them.
const EVENTS: usize = 2;
const SOON: Duration = Duration::from_millis(80);
/// Of what is open on the layer of the menus.
const OPEN: Rect = Rect::new(120.0, 120.0, 200.0, 200.0);

fn button(name: &str) -> Arc<FakeElement> {
    FakeElement::new("AXButton").titled(name).doing(&["AXPress"])
}

fn sheet(inside: &[Arc<FakeElement>]) -> Arc<FakeElement> {
    FakeElement::new("AXSheet").around(inside)
}

/// A window that says it is one of these.
fn kind(subrole: &str, inside: &[Arc<FakeElement>]) -> Arc<FakeElement> {
    window("Notes", inside).with("AXSubrole", Attribute::Text(subrole.into()))
}

/// All that the app has, the window in front first.
fn shows(world: &World, pid: i32, all: &[Arc<FakeElement>]) {
    let app = FakeElement::new("AXApplication").of(pid).around(all);
    let front: Handle = all[0].clone();
    world
        .desk
        .describe(pid, app.with("AXFocusedWindow", Attribute::Element(front)));
}

/// Notes is in front and asks this, over its window.
fn asks(world: &World, question: &Arc<FakeElement>) {
    shows(world, NOTES, &[window("Notes", slice::from_ref(question))]);
}

/// This happens a moment after somebody told the element to do something.
fn once_told(element: &Arc<FakeElement>, happens: impl FnOnce() + Send + 'static) {
    let element = element.clone();
    thread::spawn(move || {
        while element.done().is_empty() {
            thread::sleep(LOOK);
        }
        thread::sleep(SOON);
        happens();
    });
}

/// The question goes when somebody presses that.
fn goes_with(button: &Arc<FakeElement>, question: &Arc<FakeElement>) {
    let question = question.clone();
    once_told(button, move || question.forget());
}

impl World {
    fn cancel(&mut self, any: bool, scope: &Scope) -> Result<Done, &'static str> {
        code(self.run(Order::Cancel { any }, scope))
    }

    fn cancels(&mut self) -> Result<Done, &'static str> {
        self.cancel(true, &everywhere(Mode::Drive))
    }
}

#[test]
fn a_question_goes_with_its_button() {
    for mode in [Mode::Drive, Mode::Background] {
        let mut world = world();
        let no = button("Cancel");
        let question = sheet(&[button("Terminate"), no.clone()]);
        asks(&world, &question);
        goes_with(&no, &question);
        let began = Instant::now();
        let done = world.cancel(false, &everywhere(mode)).unwrap();
        assert!(done.at > began, "no picture of before shows it");
        assert_eq!(no.done(), ["AXPress"], "{mode:?}");
        assert!(world.sent.sent().is_empty(), "no mouse and no keys");
    }
}

/// Its window was only put away, for the next time.
#[test]
fn a_question_has_gone_when_its_app_shows_something_else() {
    let mut world = world();
    let no = button("Cancel");
    shows(&world, NOTES, &[kind("AXDialog", slice::from_ref(&no))]);
    let desk = world.desk.clone();
    once_told(&no, move || {
        let (app, plain) = (FakeElement::new("AXApplication").of(NOTES), window("Notes", &[]));
        desk.describe(NOTES, app.with("AXFocusedWindow", Attribute::Element(plain)));
    });
    assert!(world.cancels().is_ok());
    assert_eq!(no.done(), ["AXPress"]);
}

#[test]
fn without_a_button_for_it_an_escape_goes_to_that_app_alone() {
    let page = |inside: &Arc<FakeElement>| {
        let subrole = Attribute::Text("AXApplicationAlertDialog".into());
        let dialog = FakeElement::new("AXGroup").with("AXSubrole", subrole);
        dialog.around(slice::from_ref(inside))
    };
    let modal =
        |inside: &Arc<FakeElement>| kind("AXDialog", slice::from_ref(inside)).with("AXModal", Attribute::Flag(true));
    for is_page in [true, false] {
        let mut world = world();
        let ok = button("OK");
        let question = if is_page { page(&ok) } else { modal(&ok) };
        let app = FakeElement::new("AXApplication")
            .of(NOTES)
            .around(slice::from_ref(&question));
        let front = if is_page {
            window("Notes", &[])
        } else {
            question.clone()
        };
        let app = app.with("AXFocusedWindow", Attribute::Element(front));
        world
            .desk
            .describe(NOTES, app.with("AXFocusedUIElement", Attribute::Element(ok.clone())));
        world.later(EVENTS, SOON, move |_| question.forget());
        assert!(world.cancels().is_ok());
        assert_eq!(world.keys(), [("escape", To::Process(NOTES))]);
        assert!(ok.done().is_empty());
    }
}

/// It would stop what runs in a terminal, and the user works there all day.
#[test]
fn no_escape_goes_out_where_nothing_is_asked() {
    let screen = || FakeElement::new("AXTextArea").holding("❯ cancel the order");
    for front in [
        kind("AXStandardWindow", &[screen()]),
        // As one without a title bar may say, and one that comes down with a
        // shortcut.
        kind("AXDialog", &[screen()]),
        kind("AXSystemDialog", &[screen(), button("New Tab")]),
        kind("AXFloatingWindow", &[screen(), button("Cancel")]),
    ] {
        let mut world = world();
        world.desk.quit(NOTES);
        world.desk.open_app(NOTES, "Terminal", TERMINAL);
        shows(&world, NOTES, slice::from_ref(&front));
        // A help tag lies where the menus are.
        world.desk.float_window(MENU, NOTES, OPEN);
        for scope in &drive_and_background() {
            let refused = world.cancel(
                true,
                &Scope {
                    app: None,
                    ..scope.clone()
                },
            );
            assert_eq!(refused, Err("nothing_to_cancel"));
        }
        assert!(world.sent.sent().is_empty());
    }
}

/// It goes by itself while somebody looks for a button in it, and what is under
/// it would get the key.
#[test]
fn no_escape_goes_out_once_the_question_has_gone() {
    let mut world = world();
    let question = sheet(&[]);
    let me = Arc::downgrade(&question);
    let goes = move || {
        let question = me.upgrade().unwrap();
        if question.was_asked("AXCancelButton") {
            question.forget();
        }
    };
    asks(&world, &question.clone().meanwhile(goes));
    assert!(world.cancels().is_ok());
    assert!(question.was_asked("AXCancelButton") && world.sent.sent().is_empty());
}

#[test]
fn what_may_hold_a_text_goes_only_when_any_may() {
    let mut world = world();
    let no = button("Cancel");
    let form = FakeElement::new("AXGroup").around(&[FakeElement::new("AXTextField").holding("Report")]);
    let question = sheet(&[form, no.clone()]);
    asks(&world, &question);
    goes_with(&no, &question);
    let drive = everywhere(Mode::Drive);
    let refused = world.run(Order::Cancel { any: false }, &drive).unwrap_err();
    assert_eq!(
        refused.error,
        "nothing_to_cancel: there is something to write in what it asks"
    );
    assert_eq!((refused.at, no.done().len()), (None, 0));
    assert!(world.cancel(true, &drive).is_ok());
    assert_eq!(no.done(), ["AXPress"]);
}

#[test]
fn what_is_still_asked_is_not_cancelled() {
    let ways: [fn(Arc<FakeElement>); 2] = [
        // Its app has one more question about it.
        |question| drop(question.around(&[sheet(&[button("Discard"), button("Cancel")])])),
        // Its app has no time to say so. That is no sign that it has gone.
        |question| drop(question.silent_on("AXRole", Unanswered::NoReply)),
    ];
    for stays in ways {
        let mut world = world();
        let no = button("Cancel");
        let question = sheet(slice::from_ref(&no));
        asks(&world, &question);
        once_told(&no, move || stays(question));
        let refused = world
            .run(Order::Cancel { any: true }, &everywhere(Mode::Drive))
            .unwrap_err();
        assert_eq!(refused.error, "not_closed");
        assert!(refused.at.is_some(), "the button was pressed");
        assert_eq!(no.done(), ["AXPress"], "once");
    }
}

#[test]
fn a_menu_goes_before_the_question_that_it_is_in() {
    for does in [&["AXCancel"][..], &[]] {
        let mut world = world();
        let no = button("Cancel");
        let item = FakeElement::new("AXMenuItem").titled("PDF").placed(OPEN);
        let inner = FakeElement::new("AXMenu").placed(OPEN).around(&[item]).doing(does);
        let item = FakeElement::new("AXMenuItem")
            .titled("Format")
            .around(slice::from_ref(&inner));
        let menu = FakeElement::new("AXMenu")
            .placed(OPEN)
            .around(&[item.placed(OPEN)])
            .doing(does);
        shows(
            &world,
            NOTES,
            &[window("Notes", &[sheet(slice::from_ref(&no))]), menu.clone()],
        );
        world.desk.float_window(MENU, NOTES, OPEN);
        let desk = world.desk.clone();
        once_told(&menu, move || desk.close_window(MENU));
        world.later(EVENTS, SOON, |desk| desk.close_window(MENU));
        assert!(world.cancel(false, &everywhere(Mode::Drive)).is_ok());
        assert_eq!(menu.done(), does, "all of it");
        let keys: &[_] = if does.is_empty() {
            &[("escape", To::Process(NOTES))]
        } else {
            &[]
        };
        assert_eq!(world.keys(), keys);
        assert!(inner.done().is_empty() && no.done().is_empty());
    }
}

#[test]
fn only_what_the_app_in_front_asks_is_cancelled() {
    let mut world = world();
    let [notes, chats, ours] = ["Cancel"; 3].map(button);
    asks(&world, &sheet(slice::from_ref(&notes)));
    shows(&world, CHAT, &[window("Chat", &[])]);
    world.desk.bring_forward(CHAT);
    assert_eq!(world.cancels(), Err("nothing_to_cancel"));
    // The agent may act in Notes alone, and that is not in front.
    shows(&world, CHAT, &[sheet(slice::from_ref(&chats))]);
    assert_eq!(world.cancel(true, &only_notes(Mode::Drive)), Err("nothing_to_cancel"));
    world.desk.open_app(own(), "Freefall", "org.example.freefall");
    shows(&world, own(), &[sheet(slice::from_ref(&ours))]);
    assert_eq!(
        world.cancels(),
        Err("nothing_to_cancel"),
        "its own windows have their own keys"
    );
    assert!([&notes, &chats, &ours].iter().all(|no| no.done().is_empty()));

    world.desk.bring_forward(NOTES);
    let question = sheet(slice::from_ref(&notes));
    asks(&world, &question);
    goes_with(&notes, &question);
    assert!(world.cancel(true, &only_notes(Mode::Background)).is_ok());
    assert_eq!(notes.done(), ["AXPress"]);
}

#[test]
fn an_app_that_says_nothing_gets_no_key() {
    let mut world = world();
    let app = FakeElement::new("AXApplication").of(NOTES);
    world
        .desk
        .describe(NOTES, app.silent_on("AXFocusedWindow", Unanswered::NoReply));
    let refused = world
        .run(Order::Cancel { any: true }, &everywhere(Mode::Drive))
        .unwrap_err();
    assert_eq!(
        refused.error,
        "nothing_to_cancel: the app in front does not say what it shows"
    );
    assert!(world.sent.sent().is_empty());
}

#[test]
fn a_dry_run_only_looks() {
    let mut world = world();
    let (no, dry) = (button("Cancel"), everywhere(Mode::DryRun));
    asks(&world, &sheet(slice::from_ref(&no)));
    assert!(world.cancel(true, &dry).is_ok());
    asks(&world, &button("Edit"));
    assert_eq!(world.cancel(true, &dry), Err("nothing_to_cancel"));
    assert!(no.done().is_empty() && world.sent.sent().is_empty());
}

#[test]
fn nobody_waits_for_it_after_a_stop() {
    let mut world = world();
    let no = button("Cancel");
    asks(&world, &sheet(slice::from_ref(&no)));
    let brake = world.brake.clone();
    once_told(&no, move || brake.pull());
    assert_eq!(world.cancels(), Err("interrupted"));
}
