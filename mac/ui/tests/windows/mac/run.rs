//! The program from its start to its end. AppKit ends the whole process, so
//! each of these is a child of this one, with a Mac that is not there.

use std::env;
use std::io::{BufRead, BufReader, Read};
use std::process::{self, Command, Stdio};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use block2::RcBlock;
use freefall_app::View;
use freefall_ui::testing::run_on;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSRunningApplication};
use objc2_foundation::NSTimer;
use tokio::sync::{mpsc, watch};

use super::stage::Mac;

const CHILD: &str = "--child";
const SLOW: &str = "slow";
const STUCK: &str = "stuck";
const GONE: &str = "gone";
/// Another program quits these. Where the second one runs, that is a page of
/// System Settings.
const ASKED: &str = "asked";
const ALLOWED: &str = "allowed";

pub fn the_program_ends_once_the_app_has_put_everything_back(_: MainThreadMarker) {
    assert_eq!(run(SLOW).0, "everything is back\nthe end\n");
}

pub fn the_program_does_not_wait_forever_for_the_app(_: MainThreadMarker) {
    let (said, took) = run(STUCK);
    assert_eq!(said, "the end\n");
    assert!(took >= Duration::from_secs(3), "{took:?}");
}

pub fn the_program_ends_with_the_app(_: MainThreadMarker) {
    assert_eq!(run(GONE).0, "the end\n");
}

pub fn the_app_opens_again_when_system_settings_quits_it(_: MainThreadMarker) {
    assert_eq!(quit(ALLOWED), "everything is back\nit opens again\nthe end\n");
    assert_eq!(quit(ASKED), "everything is back\nthe end\n");
}

/// What it said, and how long it took.
fn run(app: &str) -> (String, Duration) {
    let start = Instant::now();
    let child = child(app).output().expect("it starts");
    assert!(child.status.success(), "{child:?}");
    (String::from_utf8_lossy(&child.stdout).into(), start.elapsed())
}

/// What it said once this program had asked it to quit.
fn quit(app: &str) -> String {
    let mut child = child(app).stdout(Stdio::piped()).spawn().expect("it starts");
    let mut says = BufReader::new(child.stdout.take().expect("it can say something"));
    let mut said = String::new();
    says.read_line(&mut said).expect("it says that it runs");
    let running = NSRunningApplication::runningApplicationWithProcessIdentifier(child.id() as i32);
    assert!(running.expect("macOS knows it").terminate());
    said.clear();
    says.read_to_string(&mut said).expect("it says how it ends");
    let end = child.wait().expect("it has ended");
    assert!(end.success(), "{end} {said:?}");
    said
}

fn child(app: &str) -> Command {
    let mut child = Command::new(env::current_exe().expect("the tests are a program"));
    child.args([CHILD, app]);
    child
}

/// Only in a child, which says how its app behaves.
pub fn as_a_child(words: &[String], mtm: MainThreadMarker) {
    let [child, app] = words else { return };
    if child != CHILD {
        return;
    }
    let app = app.clone();
    let settings = (app == ALLOWED).then(|| env::current_exe().expect("the parent is the same program"));
    let mac = Rc::new(Mac {
        settings: settings.into_iter().collect(),
        ..Mac::default()
    });
    let is_asked = app == ASKED || app == ALLOWED;
    let (tell, view) = watch::channel(View::default());
    let (wishes, mut wished) = mpsc::unbounded_channel();
    let back = Arc::new(OnceLock::new());
    let is_back = back.clone();
    let stuck = RcBlock::new(|_| process::exit(1));
    // SAFETY: the timer runs on this thread, the main one.
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(20.0, false, &stuck) };
    if app == GONE {
        drop(tell);
    } else {
        thread::spawn(move || {
            while wished.blocking_recv().is_some() {}
            if app == STUCK {
                thread::park();
            }
            thread::sleep(Duration::from_millis(100));
            println!("everything is back");
            let _ = is_back.set(Instant::now());
            drop(tell);
        });
        let quit = RcBlock::new(move |_| match is_asked {
            true => println!("it runs"),
            false => NSApplication::sharedApplication(mtm).terminate(None),
        });
        // SAFETY: as above.
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.1, false, &quit) };
    }
    let there = mac.clone();
    let last = move || {
        if there.comes_back.get() {
            println!("it opens again");
        }
        // It has three seconds of patience, for an app that is stuck.
        let is_late = back
            .get()
            .is_some_and(|back: &Instant| back.elapsed() > Duration::from_secs(2));
        println!("{}", if is_late { "the end, too late" } else { "the end" });
    };
    run_on(mac, view, wishes, last, mtm);
    unreachable!("AppKit ends the program");
}
