//! The program from its start to its end. AppKit ends the whole process, so
//! each of these is a child of this one, with a Mac that is not there.

use std::env;
use std::process::Command;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use block2::RcBlock;
use freefall_app::View;
use freefall_ui::testing::run_on;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_foundation::NSTimer;
use tokio::sync::{mpsc, watch};

use super::stage::Mac;

const CHILD: &str = "--child";
const SLOW: &str = "slow";
const STUCK: &str = "stuck";
const GONE: &str = "gone";

pub fn the_program_ends_once_the_app_has_put_everything_back(_: MainThreadMarker) {
    let (said, took) = run(SLOW);
    assert_eq!(said, "everything is back\nthe end\n");
    assert!(took < Duration::from_secs(3), "{took:?}");
}

pub fn the_program_does_not_wait_forever_for_the_app(_: MainThreadMarker) {
    let (said, took) = run(STUCK);
    assert_eq!(said, "the end\n");
    assert!(took >= Duration::from_secs(3), "{took:?}");
}

pub fn the_program_ends_with_the_app(_: MainThreadMarker) {
    let (_, took) = run(GONE);
    assert!(took < Duration::from_secs(3), "{took:?}");
}

/// What it said, and how long it took.
fn run(app: &str) -> (String, Duration) {
    let start = Instant::now();
    let this = env::current_exe().expect("the tests are a program");
    let child = Command::new(this).args([CHILD, app]).output().expect("it starts");
    assert!(child.status.success(), "{child:?}");
    (String::from_utf8_lossy(&child.stdout).into(), start.elapsed())
}

/// Only in a child, which says how its app behaves.
pub fn as_a_child(words: &[String], mtm: MainThreadMarker) {
    let [child, app] = words else { return };
    if child != CHILD {
        return;
    }
    let app = app.clone();
    let (tell, view) = watch::channel(View::default());
    let (wishes, mut wished) = mpsc::unbounded_channel();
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
            drop(tell);
        });
        let quit = RcBlock::new(move |_| NSApplication::sharedApplication(mtm).terminate(None));
        // SAFETY: the timer runs on this thread, the main one.
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.1, false, &quit) };
    }
    let last = || println!("the end");
    run_on(Rc::new(Mac::default()), view, wishes, last, mtm);
    unreachable!("AppKit ends the program");
}
