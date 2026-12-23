use std::cell::{Cell, RefCell};
use std::rc::Rc;

use serde_json::{Value, json};

use super::looking::{LOOK_AGAIN, PICTURE_EVERY};
use super::*;
use crate::backend::{Capture, Deed, Frame, Input};
use crate::fakes::{self, FakeCapture, FakeHandles};
use crate::plan::{Button, PlannedEvent};
use crate::privacy::{AxNode, CapturePlan, TargetBinding, WindowInfo};
use crate::safety::UserEventKind;
use crate::testing::FakeBrain;

const APP: TargetBinding = TargetBinding { pid: 42, start_time: 7 };

/// A session with a brain that says what the test says, on a fake screen.
struct World {
    client: Client,
    brain: FakeBrain,
    fakes: FakeHandles,
    /// What the user does next.
    user: Rc<RefCell<Vec<UserEvent>>>,
}

fn world(mode: Mode, app: Option<&str>) -> World {
    with(mode, app, Platform::Linux, |_| {})
}

fn with(mode: Mode, app: Option<&str>, platform: Platform, change: impl FnOnce(&mut Backends)) -> World {
    let (link, brain) = FakeBrain::start();
    let (mut backends, fakes) = fakes::backends(app.map(|_| APP));
    change(&mut backends);
    let scope = match app {
        Some(name) => CaptureScope::Private {
            display: 1,
            binding: APP,
            name: name.into(),
        },
        None => CaptureScope::FullScreen { display: 1 },
    };
    let user = Rc::new(RefCell::new(vec![]));
    let theirs = user.clone();
    let terms = Terms {
        client: "freefall-test/1".into(),
        platform,
        mode,
        scope,
        max_width: 1280,
    };
    World {
        client: Client::new(terms, link, backends, Box::new(move || Ok(theirs.take()))),
        brain,
        fakes,
        user,
    }
}

impl World {
    /// Something was asked for, and the brain has the first picture.
    fn at_work(mut self) -> World {
        self.client.ask("go").unwrap();
        self.brain.heard();
        self.client.words();
        self
    }

    /// What became of these lines: `ok`, or why not.
    fn does(&mut self, lines: &[&str]) -> Vec<String> {
        self.brain.ask_for(lines, 1);
        self.client.pump(Duration::ZERO).unwrap();
        self.results()
    }

    fn results(&mut self) -> Vec<String> {
        outcomes(&self.brain.told("computer.command.results"))
    }

    fn user_does(&self, kind: UserEventKind, t: f64) {
        self.user.borrow_mut().push(UserEvent { kind, tag: 0, t });
    }

    fn escape_twice(&self) {
        self.user_does(UserEventKind::KeyDown { escape: true }, 1.0);
        self.user_does(UserEventKind::KeyDown { escape: true }, 1.2);
    }

    fn posted(&self) -> Vec<PlannedEvent> {
        self.fakes
            .posted
            .borrow()
            .iter()
            .map(|(_, event)| event.clone())
            .collect()
    }

    /// An element of the app, as the brain knows it from the last picture.
    fn use_element(&mut self, line: &str, n: u32) -> String {
        let element = json!({"table": "t1", "n": n});
        let line = json!({"cmd_id": "0", "line": line, "frame_seq": 1, "element": element});
        self.brain.say("computer.commands", json!({ "cmds": [line] }));
        self.client.pump(Duration::ZERO).unwrap();
        self.results().concat()
    }
}

fn outcomes(all: &[Value]) -> Vec<String> {
    let results = all.iter().flat_map(|news| news["results"].as_array().unwrap());
    let error = |result: &Value| result["error"].as_str().unwrap_or("ok").to_owned();
    results.map(error).collect()
}

fn node(role: &str, title: &str, rect: [i64; 4]) -> AxNode {
    AxNode {
        role: role.into(),
        title: Some(title.into()),
        enabled: true,
        owner: Some(APP),
        rect,
        ..AxNode::default()
    }
}

/// A button and a field: 1 and 2.
fn form() -> Vec<AxNode> {
    vec![
        node("button", "Save", [300, 100, 80, 30]),
        node("field", "Name", [300, 150, 200, 30]),
    ]
}

fn kinds(heard: &[(String, Value)]) -> Vec<&str> {
    heard.iter().map(|(kind, _)| kind.as_str()).collect()
}

const UP: PlannedEvent = PlannedEvent::MouseUp { button: Button::Left };

#[test]
fn it_says_first_what_the_user_agreed_to() {
    let greeting = |mode, app, platform| {
        let mut heard = with(mode, app, platform, |_| {}).brain.heard();
        assert_eq!(kinds(&heard), ["session.create"]);
        heard.remove(0).1
    };
    let screen = greeting(Mode::DryRun, None, Platform::Linux);
    assert_eq!(screen["client"], "freefall-test/1");
    assert_eq!(
        (&screen["mode"], &screen["modes"]),
        (&json!("dry-run"), &json!(["dry-run"]))
    );
    assert_eq!(screen["platform"], "linux");
    assert_eq!(
        (&screen["target_app"], &screen["capabilities"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(screen["drive_consent"], Value::Null);

    let app = greeting(Mode::Background, Some("Notes"), Platform::Windows);
    assert_eq!(
        (&app["mode"], &app["modes"]),
        (&json!("background"), &json!(["dry-run", "background"]))
    );
    assert_eq!(app["platform"], "windows");
    assert_eq!(app["target_app"], "Notes");
    assert_eq!(app["capabilities"], json!(["ax.query", "ax.elements"]));

    let drive = greeting(Mode::Drive, None, Platform::Windows);
    assert_eq!(
        (&drive["mode"], &drive["drive_consent"]),
        (&json!("drive"), &json!(true))
    );
}

#[test]
fn a_task_begins_with_the_screen_as_it_is() {
    let mut world = world(Mode::DryRun, None);
    world.brain.heard();
    world.client.ask("say hello").unwrap();
    let heard = world.brain.heard();
    assert_eq!(kinds(&heard), ["picture", "media.frame.meta", "input.text.append"]);
    let details = &heard[1].1;
    assert_eq!((&details["seq"], &details["display"]), (&json!(1), &json!(1)));
    assert_eq!(details["region"], json!([0.0, 0.0, 1280.0, 800.0]));
    assert!(details["captured"].as_f64().unwrap() <= world.client.link.wire.clock.now());
    assert_eq!(heard[2].1, json!({"text": "say hello"}));
}

#[test]
fn a_picture_is_no_larger_than_asked_for_and_a_click_on_it_goes_where_it_should() {
    let mut world = world(Mode::Drive, None);
    world.client.terms.max_width = 320;
    world.client.ask("go").unwrap();
    let picture = world.client.seen.as_ref().unwrap();
    assert_eq!((picture.width, picture.height), (320, 200));
    assert_eq!(world.does(&["click 160 100"]), ["ok"]);
    assert_eq!(world.posted()[0], PlannedEvent::MouseMove { x: 642.0, y: 402.0 });
}

#[test]
fn while_it_works_the_brain_sees_the_screen_every_second() {
    let mut world = world(Mode::DryRun, None).at_work();
    world.client.pump(Duration::ZERO).unwrap();
    assert_eq!(*world.fakes.grabs.borrow(), 1);
    // It does not wait past the moment the next one is due.
    let began = world.client.link.now();
    world.client.pump(Duration::from_secs(9)).unwrap();
    assert_eq!(world.client.link.now() - began, PICTURE_EVERY);
    world.client.pump(Duration::ZERO).unwrap();
    assert_eq!(kinds(&world.brain.heard()), ["picture", "media.frame.meta"]);
}

/// Takes the next look now. What the brain hears of it, and when the look
/// after it is due.
fn next_look(world: &mut World) -> (usize, Duration) {
    world.client.due = world.client.link.now();
    world.client.pump(Duration::ZERO).unwrap();
    let pictures = world.brain.heard().iter().filter(|(kind, _)| kind == "picture").count();
    (pictures, world.client.due - world.client.link.now())
}

#[test]
fn after_a_deed_it_looks_often_until_something_changes() {
    let world = world(Mode::Background, Some("Notes"));
    *world.fakes.tree.borrow_mut() = form();
    let mut world = world.at_work();
    assert_eq!(world.does(&["say \"hello\""]), ["ok"]);
    assert_eq!(next_look(&mut world), (1, PICTURE_EVERY));

    assert_eq!(world.use_element("press #1", 1), "ok");
    assert_eq!(world.client.due, world.client.link.now() + LOOK_AGAIN);
    let reads = world.fakes.ax_reads.borrow().len();
    for _ in 0..3 {
        assert_eq!(next_look(&mut world), (0, LOOK_AGAIN));
    }
    assert_eq!(world.fakes.ax_reads.borrow().len(), reads, "the app is left in peace");
    world.fakes.screen.borrow_mut().rgb.fill(9);
    assert_eq!(next_look(&mut world), (1, PICTURE_EVERY));

    // Not for ever, if nothing comes of it.
    assert_eq!(world.use_element("press #1", 1), "ok");
    assert_eq!(next_look(&mut world), (0, LOOK_AGAIN));
    world.client.expects = Some(world.client.link.now());
    assert_eq!(next_look(&mut world), (1, PICTURE_EVERY));
}

#[test]
fn nothing_comes_of_what_is_only_planned() {
    let mut world = world(Mode::DryRun, None).at_work();
    assert_eq!(world.does(&["click 10 10"]), ["ok"]);
    assert_eq!(next_look(&mut world), (1, PICTURE_EVERY));
}

#[test]
fn of_an_app_only_its_windows_and_its_elements_are_shown() {
    let mut world = world(Mode::DryRun, Some("Notes"));
    *world.fakes.tree.borrow_mut() = form();
    world.brain.heard();
    world.client.ask("go").unwrap();
    let heard = world.brain.heard();
    assert_eq!(
        kinds(&heard),
        ["picture", "media.frame.meta", "ax.elements", "input.text.append"]
    );
    let (details, elements) = (&heard[1].1, &heard[2].1);
    assert_eq!(
        (&details["region"], &details["windows"]),
        (&json!([92.0, 92.0, 816.0, 516.0]), &json!(1))
    );
    assert_eq!((&elements["table"], &elements["frame_seq"]), (&json!("t1"), &json!(1)));
    assert_eq!(elements["elements"].as_array().unwrap().len(), 2);
    assert_eq!(world.fakes.ax_reads.borrow()[..], [APP]);

    world.brain.say("ax.query", json!({"query_id": "q"}));
    world.client.pump(Duration::ZERO).unwrap();
    let answer = &world.brain.told("ax.result")[0];
    assert_eq!(
        (&answer["query_id"], &answer["elements"]),
        (&json!("q"), &elements["elements"])
    );
}

#[test]
fn of_the_whole_screen_no_elements_are_read() {
    let mut world = world(Mode::DryRun, None).at_work();
    *world.fakes.tree.borrow_mut() = form();
    world.brain.say("ax.query", json!({"query_id": "q", "app": "Mail"}));
    world.client.pump(Duration::ZERO).unwrap();
    assert_eq!(
        world.brain.told("ax.result"),
        [json!({"query_id": "q", "elements": []})]
    );
    assert!(world.fakes.ax_reads.borrow().is_empty());
}

/// Its window is closed after it was listed and before it is looked at.
struct Closing(Box<dyn Capture>);

impl Capture for Closing {
    fn displays(&self) -> Vec<[f64; 4]> {
        self.0.displays()
    }
    fn windows(&self) -> Vec<WindowInfo> {
        self.0.windows()
    }
    fn grab(&mut self, _: u32, _: &CapturePlan) -> Result<Option<Frame>, String> {
        Ok(None)
    }
}

#[test]
fn an_app_without_a_window_shows_nothing_and_says_so_once() {
    let without = |backends: &mut Backends| backends.capture = Box::new(FakeCapture::new());
    let closing = |backends: &mut Backends| {
        let open = mem::replace(&mut backends.capture, Box::new(FakeCapture::new()));
        backends.capture = Box::new(Closing(open));
    };
    for change in [&without as &dyn Fn(&mut Backends), &closing] {
        let mut world = with(Mode::DryRun, Some("Notes"), Platform::Linux, change);
        world.brain.heard();
        world.client.ask("go").unwrap();
        for _ in 0..3 {
            world.client.due = world.client.link.now();
            world.client.pump(Duration::ZERO).unwrap();
        }
        assert_eq!(kinds(&world.brain.heard()), ["input.text.append"]);
        assert_eq!(
            world.client.words(),
            ["nothing to show: Notes has no visible window on its display"]
        );
    }
}

#[test]
fn it_ends_with_the_app_and_never_shows_another() {
    let mut gone = world(Mode::DryRun, Some("Notes"));
    // Another process has its number by now.
    gone.fakes.alive.borrow_mut().insert(APP.pid, APP.start_time + 1);
    assert_eq!(gone.client.ask("go"), Err("Notes was closed".into()));

    let mut other = with(Mode::DryRun, Some("Notes"), Platform::Linux, |backends| {
        let mut capture = FakeCapture::new();
        capture.windows = backends.capture.windows();
        capture.owner = Some(TargetBinding { pid: 1, start_time: 1 });
        backends.capture = Box::new(capture);
    });
    other.brain.heard();
    assert!(other.client.ask("go").unwrap_err().contains("not of the app"));
    assert!(other.brain.heard().is_empty());
}

#[test]
fn a_dry_run_tells_what_it_would_do() {
    let mut world = world(Mode::DryRun, None).at_work();
    let lines = [
        "say \"Hi\"",
        "click 640 360",
        "type \"a\"",
        "open \"Notes\"",
        "release all",
        "done \"Hi\"",
    ];
    assert_eq!(world.does(&lines), ["ok"; 6]);
    assert!(world.posted().is_empty());
    assert_eq!(
        world.client.words(),
        ["click 640 360", "type \"a\"", "open \"Notes\"", "release all"]
    );
    world.brain.say("say", json!({"text": "Hi"}));
    world.client.pump(Duration::ZERO).unwrap();
    assert_eq!(world.client.words(), ["Hi"]);
}

#[test]
fn what_cannot_be_done_comes_back_with_the_reason() {
    let mut world = world(Mode::DryRun, None).at_work();
    for (line, why) in [
        ("click 5000 5", "outside screenshot"),
        ("dance", "unparsed"),
        ("press #1", ""),
        ("copy 0 0 20 20", "cannot copy"),
    ] {
        let result = world.does(&[line]).concat();
        assert!(
            result.starts_with("bad_command") && result.contains(why),
            "{line}: {result}"
        );
        // The user reads why, and no code.
        let words = world.client.words().concat();
        assert!(words.starts_with(&format!("“{line}” did not run: ")), "{words}");
        assert!(words.contains(why) && !words.contains("bad_command"), "{words}");
    }
    let of_drive = json!({"cmd_id": "0", "line": "click 1 1", "frame_seq": 1, "mode": "drive"});
    world.brain.say("computer.commands", json!({ "cmds": [of_drive] }));
    world.client.pump(Duration::ZERO).unwrap();
    assert_eq!(world.results(), ["bad_command: mode drive in a dry-run session"]);
    // Nobody knows where the pixels of that picture are.
    world.brain.ask_for(&["click 1 1", "press a"], 9);
    world.client.pump(Duration::ZERO).unwrap();
    assert_eq!(world.results(), ["no_frame_mapping", "ok"]);
}

#[test]
fn a_line_is_about_the_picture_it_was_written_for() {
    let mut world = world(Mode::Background, Some("Notes")).at_work();
    assert_eq!(world.does(&["click 0 0"]), ["ok"]);
    let (x, y) = (92.0 + 816.0 / 1280.0 / 2.0, 92.0 + 516.0 / 800.0 / 2.0);
    assert_eq!(world.posted()[0], PlannedEvent::MouseMove { x, y });
    assert!(
        world
            .fakes
            .posted
            .borrow()
            .iter()
            .all(|(mode, _)| *mode == Mode::Background)
    );
}

#[test]
fn the_keys_have_the_names_of_the_system() {
    let pressed = |platform| {
        let mut world = with(Mode::Drive, None, platform, |_| {}).at_work();
        assert_eq!(world.does(&["press delete"]), ["ok"]);
        match &world.posted()[0] {
            PlannedEvent::KeyDown { key } => *key,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(pressed(Platform::Windows), "forwarddelete");
    assert_eq!(pressed(Platform::Linux), "delete");
}

#[test]
fn elements_are_used_without_the_pointer() {
    let world = world(Mode::Background, Some("Notes"));
    *world.fakes.tree.borrow_mut() = form();
    let mut world = world.at_work();
    assert_eq!(world.use_element("press #1", 1), "ok");
    assert_eq!(world.use_element("type #2 \"Ada\"", 2), "ok");
    let acted = [("Save".into(), Deed::Press), ("Name".into(), Deed::Type("Ada".into()))];
    assert_eq!(world.fakes.acted.take(), acted);
    assert_eq!(world.client.words(), ["press #1 (Save)", "type #2 \"Ada\" (Name)"]);
    assert!(world.posted().is_empty());

    // Both would bring the window to the front.
    assert!(world.use_element("focus #2", 2).starts_with("background_focus"));
    assert!(world.use_element("press #2", 2).starts_with("background_focus"));
    assert!(world.fakes.acted.borrow().is_empty());
}

#[test]
fn an_element_that_is_another_by_now_is_left_alone() {
    let world = world(Mode::Background, Some("Notes"));
    *world.fakes.tree.borrow_mut() = form();
    let mut world = world.at_work();
    let change = |world: &World, change: fn(&mut AxNode)| {
        let mut tree = form();
        change(&mut tree[0]);
        *world.fakes.tree.borrow_mut() = tree;
    };
    change(&world, |save| save.rect[0] += 1);
    assert_eq!(world.use_element("press #1", 1), "ok");
    for other in [
        |save: &mut AxNode| save.rect[0] += 2,
        |save: &mut AxNode| save.title = Some("Delete".into()),
    ] {
        change(&world, other);
        assert_eq!(world.use_element("press #1", 1), "stale_target");
    }
    change(&world, |save| save.enabled = false);
    assert_eq!(world.use_element("press #1", 1), "element_disabled");
    assert_eq!(world.use_element("press #9", 9), "stale_target");
    assert_eq!(world.fakes.acted.borrow().len(), 1);
}

#[test]
fn only_the_app_it_is_about_may_be_opened() {
    let mut about_one = world(Mode::Background, Some("notepad")).at_work();
    assert_eq!(about_one.does(&["open \"Mail\""]), ["off_target_app"]);
    let cannot = "bad_command: this client cannot open apps or folders yet";
    assert_eq!(about_one.does(&["open \"Notepad.exe\""]), [cannot]);
    assert_eq!(world(Mode::Drive, None).at_work().does(&["open \"Mail\""]), [cannot]);
}

#[test]
fn it_knows_no_tabs_by_their_name() {
    let cannot = "bad_command: this client cannot go to a tab by its name yet";
    for (mode, answer) in [(Mode::Drive, cannot), (Mode::DryRun, "ok")] {
        assert_eq!(world(mode, None).at_work().does(&["tab \"Audio\""]), [answer]);
    }
}

#[test]
fn guide_never_acts() {
    let mut world = world(Mode::Guide, None).at_work();
    let done = world.does(&["say \"Look here\"", "point 10 20 \"Save\"", "click 10 20"]);
    assert_eq!(done, ["ok", "ok", "bad_command: guide mode never acts"]);
    assert!(world.posted().is_empty());
    assert_eq!(world.client.words()[0], "point 10 20 \"Save\"");
}

#[test]
fn a_question_nobody_can_be_asked_is_answered_no() {
    let mut world = world(Mode::Background, Some("Notes")).at_work();
    let question = json!({"confirm_id": "c", "cmd_id": "1", "summary": "Send the message", "countdown_s": 9});
    world.brain.say("confirm.request", question);
    world.client.pump(Duration::ZERO).unwrap();
    assert_eq!(
        world.brain.told("confirm.reply"),
        [json!({"confirm_id": "c", "approved": false})]
    );
    assert!(world.client.words()[0].ends_with("Send the message"));
}

#[test]
fn a_wait_holds_the_next_line_and_nothing_else() {
    let mut world = world(Mode::DryRun, None).at_work();
    assert!(world.does(&["wait 30", "click 1 1"]).is_empty());
    world.brain.say("ax.query", json!({"query_id": "q"}));
    world.client.pump(Duration::ZERO).unwrap();
    assert_eq!(world.brain.told("ax.result").len(), 1);
    // It goes on as soon as the wait is over.
    let began = world.client.link.now();
    while world.client.queue.len() > 1 {
        world.client.pump(Duration::from_secs(9)).unwrap();
    }
    assert_eq!(world.client.link.now() - began, Duration::from_millis(30));
    world.client.pump(Duration::ZERO).unwrap();
    assert_eq!(world.results(), ["ok", "ok"]);
}

#[test]
fn when_the_task_is_over_nothing_more_is_done_and_nothing_stays_held() {
    let mut world = world(Mode::Drive, None).at_work();
    assert_eq!(world.does(&["hold shift", "wait 9000", "click 1 1"]), ["ok"]);
    world.brain.label(Label::Working);
    world.client.pump(Duration::ZERO).unwrap();
    assert_eq!(world.fakes.held.borrow().names(), ["shift"]);
    world.brain.label(Label::Listening);
    world.client.pump(Duration::ZERO).unwrap();
    assert!(world.fakes.held.borrow().is_empty() && world.client.queue.is_empty());
    assert_eq!(world.does(&["press a"]), ["ok"]);
}

#[test]
fn escape_twice_stops_it_until_it_is_asked_again() {
    for mode in [Mode::DryRun, Mode::Background] {
        let mut world = world(mode, Some("Notes")).at_work();
        assert_eq!(world.does(&["wait 9000", "press a"]), [""; 0]);
        world.escape_twice();
        world.client.pump(Duration::ZERO).unwrap();
        let heard = world.brain.heard();
        assert_eq!(kinds(&heard)[0], "computer.input.nack", "{mode:?}");
        assert_eq!(
            heard[0].1,
            json!({"scope": "escape", "cmd_ids": ["0", "1"], "released": []})
        );
        let results: Vec<Value> = heard[1..].iter().map(|(_, data)| data.clone()).collect();
        assert_eq!(outcomes(&results), ["bad_command: interrupted by the user"; 2]);
        // Those were on their way.
        assert_eq!(
            world.does(&["wait 9000", "press b"]),
            ["bad_command: stopped by the user"; 2]
        );
        assert!(world.posted().is_empty());

        world.client.ask("again").unwrap();
        world.brain.heard();
        assert_eq!(world.does(&["press c"]), ["ok"]);
    }
}

#[test]
fn where_both_use_the_same_keyboard_the_first_escape_already_stops_it() {
    let mut world = world(Mode::Drive, None).at_work();
    world.brain.ask_for(&["wait 9000"], 1);
    world.client.pump(Duration::ZERO).unwrap();
    world.escape_twice();
    world.client.pump(Duration::ZERO).unwrap();
    let stops = world.brain.told("computer.input.nack");
    let scopes: Vec<_> = stops.iter().map(|stop| &stop["scope"]).collect();
    assert_eq!(scopes, ["user-input", "escape"]);
}

#[test]
fn a_stop_before_a_task_is_not_about_it() {
    let mut world = world(Mode::DryRun, None).at_work();
    world.escape_twice();
    world.client.ask("again").unwrap();
    assert!(!kinds(&world.brain.heard()).contains(&"computer.input.nack"));
    assert_eq!(world.does(&["press a"]), ["ok"]);
}

#[test]
fn the_user_takes_over_what_both_use() {
    let mut world = world(Mode::Drive, None).at_work();
    assert_eq!(world.does(&["move 10 72", "hold mouse", "move 70 74"]), ["ok"; 3]);
    // Nothing waits, but the button is down.
    world.user_does(UserEventKind::KeyDown { escape: false }, 5.0);
    world.client.pump(Duration::ZERO).unwrap();
    let stopped = &world.brain.told("computer.input.nack")[0];
    assert_eq!(
        *stopped,
        json!({"scope": "user-input", "cmd_ids": [], "released": ["mouse_left"]})
    );
    // Back to where it went down, so that nothing is dropped elsewhere.
    let back = PlannedEvent::MouseMove { x: 10.5, y: 72.5 };
    assert!(world.posted().ends_with(&[back, UP]));

    // Elsewhere both have their own.
    let mut world = self::world(Mode::Background, Some("Notes")).at_work();
    world.brain.ask_for(&["wait 9000"], 1);
    world.client.pump(Duration::ZERO).unwrap();
    world.user_does(UserEventKind::MouseDown, 5.0);
    world.client.pump(Duration::ZERO).unwrap();
    assert!(world.brain.told("computer.input.nack").is_empty());
}

#[test]
fn the_user_goes_before_the_next_line() {
    let mut world = world(Mode::Drive, None).at_work();
    let looks = Rc::new(Cell::new(0));
    let looked = looks.clone();
    // They use the mouse right after the first line.
    world.client.user = Box::new(move || {
        looked.set(looked.get() + 1);
        let kind = UserEventKind::MouseDown;
        let is_then = looked.get() == 3;
        let event = is_then.then_some(UserEvent { kind, tag: 0, t: 1.0 });
        Ok(event.into_iter().collect())
    });
    let results = world.does(&["press a", "press b", "press c"]);
    let interrupted = "bad_command: interrupted by the user";
    assert_eq!(results, ["ok", interrupted, interrupted]);
    assert_eq!(world.posted().len(), 2);
}

#[test]
fn it_ends_when_nobody_would_see_the_user_stop_it() {
    // How often it still saw them: not at all, or up to the second line.
    for (seen, done) in [(0, 0), (2, 1)] {
        let mut world = world(Mode::Background, Some("Notes")).at_work();
        let looks = Cell::new(0);
        world.client.user = Box::new(move || match looks.replace(looks.get() + 1) < seen {
            true => Ok(vec![]),
            false => Err(UNSEEN.into()),
        });
        world.brain.ask_for(&["type \"a\"", "type \"b\""], 1);
        assert_eq!(world.client.pump(Duration::ZERO), Err(UNSEEN.into()));
        assert_eq!(world.posted().len(), done);
        // Nor does it begin with something else.
        assert_eq!(world.client.ask("again"), Err(UNSEEN.into()));
    }
}

#[test]
fn a_release_ends_a_drag_where_the_pointer_is() {
    let mut world = world(Mode::Drive, None).at_work();
    assert_eq!(
        world.does(&["move 10 72", "hold mouse", "move 70 74", "release all"]),
        ["ok"; 4]
    );
    assert_eq!(world.posted().last(), Some(&UP));
    let back = PlannedEvent::MouseMove { x: 10.5, y: 72.5 };
    assert_eq!(world.posted().iter().filter(|event| **event == back).count(), 1);
}

#[test]
fn what_went_out_halfway_does_not_stay_held() {
    let mut world = world(Mode::Drive, None).at_work();
    *world.fakes.fail_after.borrow_mut() = Some(2);
    let results = world.does(&["press cmd+shift+t"]);
    assert_eq!(results, ["input: blocked part way (fake)"]);
    assert!(world.fakes.held.borrow().is_empty());
}

#[test]
fn a_window_that_took_nothing_is_explained_to_the_user() {
    struct Refuses;
    impl Input for Refuses {
        fn post(&mut self, _: &[PlannedEvent], _: Mode, _: Option<TargetBinding>) -> Result<(), String> {
            Err("off_target_window".into())
        }
    }
    let mut world = with(Mode::Background, Some("Notes"), Platform::Windows, |backends| {
        backends.input = Box::new(Refuses);
    })
    .at_work();
    assert_eq!(world.does(&["click 1 1", "press a"]), ["off_target_window"; 2]);
    let words = world.client.words();
    assert!(words[0].contains("that place is covered"), "{words:?}");
    assert!(words[1].contains("the field you mean"), "{words:?}");
}

#[test]
fn nothing_stays_held_when_it_ends() {
    let held = |end: fn(World)| {
        let mut world = world(Mode::Drive, None).at_work();
        world.does(&["hold shift"]);
        let held = world.fakes.held.clone();
        assert!(!held.borrow().is_empty());
        end(world);
        held.borrow().names()
    };
    assert!(held(drop).is_empty());
    let brain_gone = |mut world: World| {
        drop(world.brain);
        assert_eq!(world.client.pump(Duration::ZERO), Err("the brain is gone".into()));
        assert!(world.fakes.held.borrow().is_empty());
    };
    assert!(held(brain_gone).is_empty());
}

/// What the protocol has, and before each of it something of a brain that
/// knows more.
#[test]
fn nothing_the_brain_says_ends_the_session() {
    let protocol = include_str!("../../../protocol/freefall-protocol.v1.json");
    let protocol: Value = serde_json::from_str(protocol).unwrap();
    let list = |of: &Value, name: &str| of[name].as_array().cloned().unwrap_or_default();
    let mut world = world(Mode::DryRun, Some("Notes")).at_work();
    let mut kinds = 0;
    for about in protocol["$defs"].as_object().unwrap().values() {
        if about["x-direction"] != "brain-to-client" {
            continue;
        }
        for kind in list(about, "x-events") {
            kinds += 1;
            for data in list(about, "examples") {
                world.brain.say("no.such.event", json!({}));
                world.brain.say(kind.as_str().unwrap(), data.clone());
                let heard = world.client.pump(Duration::ZERO);
                assert!(matches!(heard, Ok(Some(_))), "{kind} {data}: {heard:?}");
            }
        }
    }
    assert_eq!(kinds, freefall_protocol::BRAIN_TO_CLIENT.len());
}
