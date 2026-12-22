//! On a virtual X server, with at-spi2-core and two small GTK windows, one of
//! the app it may see and one of another app that lies on top of it: the
//! screen, the elements, the user and the hands, and then the whole program
//! with its real brain, whose model plays a script.
//!
//! `clients/linux/scripts/e2e.sh` starts all of that on a Linux machine, sets
//! FREEFALL_LINUX_E2E=1 and runs these one after the other. Nothing of a real
//! screen is looked at, and nothing is typed anywhere else.

#![cfg(target_os = "linux")]

use std::time::{Duration, Instant};
use std::{env, fs, thread};

use freefall_client_core::backend::{Accessibility, AxAction, Capture, Frame, Input};
use freefall_client_core::plan::{Mapping, PlannedEvent};
use freefall_client_core::privacy::{CaptureScope, ProcessProbe, TargetBinding, element_table, plan_capture};
use freefall_client_core::safety::{EVENT_TAG, UserEventKind};
use freefall_client_core::testing::{Computer, Script};
use freefall_linux::LINUX;
use freefall_linux::atspi_dbus::DbusSource;
use freefall_linux::ax::AtspiAx;
use freefall_linux::monitor::Monitor;
use freefall_linux::proc::ProcProbe;
use freefall_linux::x11::{X11, X11Capture, XTestInput, start_monitor};
use freefall_protocol::Mode;
use freefall_protocol::brain::AxElement;
use serde_json::Value;

/// The app it may see: a blue window.
const APP: &str = "FREEFALL_FIXTURE_STATUS";
const NAME: &str = "freefall-fixture";
/// The other one is red.
const OTHER: &str = "FREEFALL_OTHER_STATUS";
/// What is in the password field of both.
const SECRET: &str = "hunter2";

fn enabled() -> bool {
    let enabled = env::var("FREEFALL_LINUX_E2E").as_deref() == Ok("1");
    if !enabled {
        eprintln!("skipped: run clients/linux/scripts/e2e.sh");
    }
    enabled
}

/// What a window says of itself: its process, and what was done to it.
fn status(window: &str) -> Value {
    let file = env::var(window).unwrap_or_else(|_| panic!("{window} is not set"));
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

fn presses(window: &str) -> u64 {
    status(window)["pressed"].as_u64().unwrap()
}

fn typed(text: &str) -> bool {
    status(APP)["name"].as_str().is_some_and(|name| name.contains(text))
}

fn binding(window: &str) -> TargetBinding {
    let pid = status(window)["pid"].as_u64().unwrap() as u32;
    TargetBinding {
        pid,
        start_time: ProcProbe.start_time(pid).expect("the window is open"),
    }
}

fn wait_for(what: &str, mut happened: impl FnMut() -> bool) {
    let too_late = Instant::now() + Duration::from_secs(5);
    while !happened() {
        assert!(Instant::now() < too_late, "still waiting for {what}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn count(frame: &Frame, color: fn(&[u8]) -> bool) -> usize {
    frame.picture.rgb.chunks_exact(3).filter(|pixel| color(pixel)).count()
}

fn red(pixel: &[u8]) -> bool {
    pixel[0] > 150 && pixel[1] < 100 && pixel[2] < 100
}

fn blue(pixel: &[u8]) -> bool {
    pixel[2] > 150 && pixel[0] < 100
}

/// The app alone, and where its picture is.
fn app_alone() -> (Frame, Mapping) {
    let target = binding(APP);
    let mut capture = X11Capture::new(X11::connect().unwrap(), Some(target)).unwrap();
    let bounds = capture.display_bounds(1).unwrap();
    let scope = CaptureScope::Private {
        display: 1,
        binding: target,
        name: NAME.into(),
    };
    // It is there once the app has drawn all of it again.
    let mut plan = None;
    wait_for("the app to draw its window", || {
        plan = plan_capture(&scope, bounds, &capture.windows());
        plan.is_some()
    });
    let plan = plan.unwrap();
    assert_eq!(plan.windows, Some(1));
    let frame = capture.grab(1, &plan).unwrap().unwrap();
    let size = [frame.picture.width as u32, frame.picture.height as u32];
    let mapping = Mapping {
        region: plan.region,
        frame: size,
    };
    (frame, mapping)
}

/// What a session would list of the app.
fn elements(ax: &mut AtspiAx<DbusSource>, picture: &Mapping) -> Vec<AxElement> {
    let target = binding(APP);
    let tree = ax.tree(target, picture).unwrap();
    assert!(!format!("{tree:?}").contains(SECRET), "{tree:?}");
    element_table(&tree, target, picture.frame).0
}

fn named(elements: &[AxElement], title: &str) -> AxElement {
    let found = elements.iter().find(|element| element.title.as_deref() == Some(title));
    found.unwrap_or_else(|| panic!("no {title}: {elements:?}")).clone()
}

#[test]
fn the_whole_screen_shows_every_app() {
    if !enabled() {
        return;
    }
    let mut capture = X11Capture::new(X11::connect().unwrap(), None).unwrap();
    assert_eq!(capture.displays().len(), 1);
    let bounds = capture.display_bounds(1).unwrap();
    assert_eq!(bounds, [0.0, 0.0, 1280.0, 800.0]);
    let windows = capture.windows();
    let place = |window| {
        let owner = binding(window);
        let place = windows
            .iter()
            .position(|window| window.owner == owner && window.on_screen);
        place.unwrap_or_else(|| panic!("no {window}: {windows:?}"))
    };
    assert!(place(OTHER) < place(APP), "the topmost first: {windows:?}");

    let plan = plan_capture(&CaptureScope::FullScreen { display: 1 }, bounds, &windows).unwrap();
    let frame = capture.grab(1, &plan).unwrap().unwrap();
    assert_eq!(
        (frame.picture.width, frame.picture.height, frame.owner),
        (1280, 800, None)
    );
    assert!(count(&frame, red) > 1000 && count(&frame, blue) > 1000);
}

#[test]
fn of_one_app_nothing_else_is_seen_even_where_another_lies_on_it() {
    if !enabled() {
        return;
    }
    let (frame, _) = app_alone();
    assert_eq!(frame.owner, Some(binding(APP)));
    assert_eq!(count(&frame, red), 0);
    assert!(count(&frame, blue) > 1000);
    assert_eq!(frame.picture.rgb[..3], [0, 0, 0], "around the window it is black");
}

#[test]
fn its_elements_are_used_without_the_pointer() {
    if !enabled() {
        return;
    }
    let x = X11::connect().unwrap();
    let (pointer, pressed, others) = (x.pointer().unwrap(), presses(APP), presses(OTHER));
    let target = binding(APP);
    let mut ax = AtspiAx::new(DbusSource::connect().unwrap(), Box::new(ProcProbe));
    let elements = elements(&mut ax, &app_alone().1);
    assert!(
        elements
            .iter()
            .all(|element| element.title.as_deref() != Some("Password")),
        "{elements:?}"
    );
    ax.act(target, &named(&elements, "Press me"), &AxAction::Press).unwrap();
    wait_for("the press", || presses(APP) == pressed + 1);
    ax.act(target, &named(&elements, "Name"), &AxAction::Focus).unwrap();
    ax.act(target, &named(&elements, "Name"), &AxAction::Insert("Ada".into()))
        .unwrap();
    wait_for("the text", || typed("Ada"));
    assert_eq!(presses(OTHER), others);
    assert_eq!(x.pointer().unwrap(), pointer);
}

#[test]
fn what_the_agent_types_is_not_taken_for_the_user() {
    if !enabled() {
        return;
    }
    let mut monitor = Monitor::start(start_monitor).unwrap();
    thread::sleep(Duration::from_millis(200));
    let escape = [
        PlannedEvent::KeyDown { key: "escape".into() },
        PlannedEvent::KeyUp { key: "escape".into() },
    ];
    let mut hands = XTestInput::new(X11::connect().unwrap()).unwrap();
    hands.post(&escape, Mode::Drive, None).unwrap();
    let mut seen = vec![];
    wait_for("Escape", || {
        seen.extend(monitor.drain());
        seen.iter()
            .any(|event| event.kind == UserEventKind::KeyDown { escape: true })
    });
    assert!(seen.iter().all(|event| event.tag == EVENT_TAG), "{seen:?}");
}

#[test]
fn the_whole_program_fills_in_a_form() {
    if !enabled() {
        return;
    }
    // By which numbers it will know the elements.
    let mut ax = AtspiAx::new(DbusSource::connect().unwrap(), Box::new(ProcProbe));
    let elements = elements(&mut ax, &app_alone().1);
    let number = |title| named(&elements, title).n.unwrap();
    let fill = format!("type #{} \"Grace\"\npress #{}", number("Name"), number("Press me"));
    drop(ax);

    let pressed = presses(APP);
    let computer = Computer::new(&[&fill, "done \"Typed and pressed\""]);
    let given = [
        "--yes",
        "--mode",
        "background",
        "--private",
        NAME,
        "--text",
        "fill in the form",
    ];
    let mut user = Script::new([]);
    let end = computer.run(&LINUX, &given, &mut user);
    let told = format!("{end:?} {:?}", user.told);
    wait_for(&format!("the form: {told}"), || {
        typed("Grace") && presses(APP) == pressed + 1
    });
}
