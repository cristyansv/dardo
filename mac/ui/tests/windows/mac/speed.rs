//! How long the user waits, off the screen: up to the first layout, before
//! macOS draws it.

use std::time::Instant;

use freefall_ui::testing::host::Key;
use freefall_ui::testing::samples;
use objc2::MainThreadMarker;

use super::app::SETTINGS;
use super::stage::Stage;

/// The first time, when AppKit makes everything, and one of the usual ones.
fn tell(what: &str, mut once: impl FnMut()) {
    let mut took = || {
        let start = Instant::now();
        once();
        start.elapsed()
    };
    let first = took();
    let mut next: Vec<_> = (0..50).map(|_| took()).collect();
    next.sort();
    println!(
        "{what}: {first:.1?} the first time, then {:.1?} ({:.1?} at most)",
        next[25], next[49]
    );
}

pub fn how_long_the_box_takes_to_open(mtm: MainThreadMarker) {
    let start = Instant::now();
    let stage = Stage::new(samples::ready(), mtm);
    println!("the app: {:.1?}", start.elapsed());
    tell("the box opens", || {
        if !stage.app.shown().is_empty() {
            stage.hot_key(Key::Open);
        }
        stage.hot_key(Key::Open);
        stage.window().layoutIfNeeded();
    });
    let mut is_working = false;
    tell("the box shows what is new", || {
        is_working = !is_working;
        stage.app.hear(if is_working {
            samples::working()
        } else {
            samples::ready()
        });
        stage.window().layoutIfNeeded();
    });
}

pub fn how_long_a_long_history_takes_to_open(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::busy(200), mtm);
    tell("200 in the history", || {
        stage.hot_key(Key::Open);
        stage.press(SETTINGS);
        stage.press("Open the history");
        stage.window().layoutIfNeeded();
        stage.close();
    });
}

/// The CPU time of the whole process, in two seconds with the box open.
pub fn what_runs_while_nothing_changes(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::working(), mtm);
    stage.hot_key(Key::Open);
    stage.wait(0.5);
    let before = cpu();
    stage.wait(2.0);
    println!("in 2 s with the box open: {:.2} ms of CPU", (cpu() - before) * 1e3);
}

fn cpu() -> f64 {
    // SAFETY: there is room for what it writes.
    let usage = unsafe {
        let mut usage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &raw mut usage);
        usage
    };
    let seconds = |time: libc::timeval| time.tv_sec as f64 + f64::from(time.tv_usec) / 1e6;
    seconds(usage.ru_utime) + seconds(usage.ru_stime)
}
