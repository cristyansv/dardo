//! On a real Windows desktop: the screen, the elements, the hands and the
//! hooks against a small window of our own, and then the whole program with
//! its real brain, whose model plays a script.
//!
//! It injects input and looks at the screen, so it only runs with
//! FREEFALL_WINDOWS_E2E=1, on a desktop you can give to it.
#![cfg(windows)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

use freefall_client_core::backend::Frame;
use freefall_client_core::plan::{Button, Mapping, PlannedEvent};
use freefall_client_core::privacy::{CaptureScope, TargetBinding, element_table, plan_capture};
use freefall_client_core::safety::{Decision, InputArbiter};
use freefall_client_core::testing::{Computer, Script};
use freefall_protocol::Mode;
use freefall_windows::keys::EXTRA_INFO;
use freefall_windows::{WINDOWS, win};

/// What is in the password field of the window.
const SECRET: &str = "fixture-secret-7f3a";
const NAME: &str = "freefall-fixture";

fn enabled() -> bool {
    let enabled = std::env::var("FREEFALL_WINDOWS_E2E").as_deref() == Ok("1");
    if !enabled {
        eprintln!("skipped: set FREEFALL_WINDOWS_E2E=1 on a Windows desktop you can give to the test");
    }
    enabled
}

/// Our window: a name, a password and a button.
struct Fixture {
    process: Child,
    said: Receiver<String>,
    target: TargetBinding,
}

impl Fixture {
    fn open() -> Fixture {
        let mut process = Command::new(env!("CARGO_BIN_EXE_freefall-fixture"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the window's program");
        let out = process.stdout.take().unwrap();
        let (tell, said) = channel();
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tell.send(line).is_err() {
                    break;
                }
            }
        });
        let ready = said.recv_timeout(Duration::from_secs(10)).expect("a window");
        let pid: u32 = ready
            .strip_prefix("ready pid=")
            .and_then(|pid| pid.parse().ok())
            .expect(&ready);
        let too_late = Instant::now() + Duration::from_secs(10);
        let target = loop {
            match win::find_target(NAME) {
                Ok(target) => break target,
                Err(why) if Instant::now() > too_late => panic!("{why}"),
                Err(_) => sleep(Duration::from_millis(100)),
            }
        };
        assert_eq!(target.pid, pid);
        Fixture { process, said, target }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
fn the_whole_program_fills_in_a_form_without_the_pointer() {
    if !enabled() {
        return;
    }
    win::init().unwrap();
    let fixture = Fixture::open();
    let target = fixture.target;

    // What it will see, and by which numbers.
    let mut screen = win::backends(Some(target)).unwrap();
    let scope = CaptureScope::Private {
        display: 1,
        binding: target,
        name: NAME.into(),
    };
    let bounds = screen.capture.display_bounds(1).unwrap();
    let plan = plan_capture(&scope, bounds, &screen.capture.windows()).expect("a window to show");
    let Frame { picture, owner } = screen.capture.grab(1, &plan).unwrap().unwrap();
    assert_eq!(owner, Some(target));
    let size = [picture.width as u32, picture.height as u32];
    let mapping = Mapping {
        region: plan.region,
        frame: size,
    };
    let tree = screen.ax.tree(target, &mapping).unwrap();
    assert!(!format!("{tree:?}").contains(SECRET), "{tree:?}");
    let (elements, _) = element_table(&tree, target, size);
    let fields: Vec<_> = elements.iter().filter(|element| element.role == "field").collect();
    let [name] = fields[..] else {
        panic!("the password too? {elements:?}")
    };
    let button = elements
        .iter()
        .find(|element| element.title.as_deref() == Some("Press me"))
        .unwrap();
    drop(screen);

    let fill = format!(
        "type #{} \"hello from freefall\"\npress #{}",
        name.n.unwrap(),
        button.n.unwrap()
    );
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
    let end = computer.run(&WINDOWS, &given, &mut user);
    let pressed = fixture.said.recv_timeout(Duration::from_secs(5));
    assert_eq!(
        pressed.as_deref(),
        Ok("pressed name=hello from freefall"),
        "{end:?} {:?}",
        user.told
    );
}

#[test]
fn the_whole_screen_is_the_main_display() {
    if !enabled() {
        return;
    }
    // Each step is told first: a crash in native code names its call.
    eprintln!("capture: backends");
    win::init().unwrap();
    let mut screen = win::backends(None).unwrap();
    let bounds = screen.capture.display_bounds(1).unwrap();
    eprintln!("capture: display 1 is {bounds:?}, grabbing");
    let plan = plan_capture(&CaptureScope::FullScreen { display: 1 }, bounds, &[]).unwrap();
    let Frame { picture, owner } = screen.capture.grab(1, &plan).unwrap().unwrap();
    eprintln!("capture: {}x{}", picture.width, picture.height);
    assert_eq!([picture.width as f64, picture.height as f64], bounds[2..]);
    assert_eq!(owner, None);
}

#[test]
fn the_hooks_tell_the_escape_of_the_user_from_that_of_the_agent() {
    if !enabled() {
        return;
    }
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_ESCAPE,
    };
    let monitor = win::monitor::Monitor::start().unwrap();
    let press_twice = |mark: usize| {
        let escape = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_ESCAPE,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: mark,
                },
            },
        };
        for _ in 0..2 {
            let inputs = [escape(KEYBD_EVENT_FLAGS(0)), escape(KEYEVENTF_KEYUP)];
            // SAFETY: two initialized keyboard records.
            unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
            sleep(Duration::from_millis(50));
        }
        sleep(Duration::from_millis(200));
        let mut arbiter = InputArbiter::default();
        let events = monitor.drain().into_iter();
        events.map(|event| arbiter.observe(event, true)).collect::<Vec<_>>()
    };
    let agent = press_twice(EXTRA_INFO);
    assert!(
        !agent.is_empty() && agent.iter().all(|decision| *decision == Decision::Ignore),
        "{agent:?}"
    );
    let user = press_twice(0);
    assert!(user.contains(&Decision::StopAll), "{user:?}");
}

/// The program does not offer Drive mode yet: this is its hands alone.
#[test]
fn what_drive_mode_holds_is_let_go_of_and_stays_on_the_app() {
    if !enabled() {
        return;
    }
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    win::init().unwrap();
    let fixture = Fixture::open();
    let mut hands = win::backends(Some(fixture.target)).unwrap().input;
    // SAFETY: only reads the state of a key.
    let shift_is_down = || unsafe { GetAsyncKeyState(0xA0) } < 0;

    let hold = [PlannedEvent::KeyDown { key: "shift".into() }];
    hands.post(&hold, Mode::Drive, None).unwrap();
    assert!(shift_is_down());
    assert_eq!(hands.held(), ["shift"]);
    // Its own shift is not one the user holds.
    hands.post(&[PlannedEvent::Sleep { ms: 1 }], Mode::Drive, None).unwrap();
    assert_eq!(hands.release_all().unwrap(), ["shift"]);
    assert!(!shift_is_down() && hands.held().is_empty());

    // Far from the window, which is at 120,120.
    let away = [
        PlannedEvent::MouseMove { x: 5.0, y: 5.0 },
        PlannedEvent::MouseDown { button: Button::Left },
    ];
    let refused = hands.post(&away, Mode::Drive, Some(fixture.target)).unwrap_err();
    assert!(refused.contains("off_target_window"), "{refused}");
    assert!(hands.held().is_empty());
}
