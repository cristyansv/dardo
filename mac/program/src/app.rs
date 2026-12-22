//! The app. Its windows are on the main thread, where AppKit wants them, and
//! everything else is on the engine's.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Instant;
use std::{io, panic, process, thread};

use freefall_app::{Places, first_view};
use freefall_hands::Layout;
use freefall_kernel::config::Env;
use freefall_stage::{Choices, Overlay, Stage};
use freefall_system::OwnWindows;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_foundation::NSBundle;
use tokio::sync::mpsc::unbounded_channel;
use tokio::sync::watch;

use crate::engine::Engine;
use crate::{VERSION, crash, mac};

/// Until the user quits.
pub fn run() -> ! {
    match start() {
        Ok(()) => unreachable!("AppKit ends the program"),
        Err(why) => {
            eprintln!("Freefall cannot start: {why}");
            freefall::leave(1)
        }
    }
}

fn start() -> io::Result<()> {
    let main = MainThreadMarker::new().expect("a program begins on its main thread");
    // Before anything that may belong to it.
    let _ = NSApplication::sharedApplication(main);
    let places = places();
    crash::write_down(places.folder.join("crashes.log"));
    let own = OwnWindows::default();
    let (layout, _following) = Layout::follow(main);
    let hands = mac::hands(layout, own.clone())?;
    let (stage, scene) = Stage::new(Choices::default(), Instant::now());
    let (touches, touched) = unbounded_channel();
    let (wishes, wished) = unbounded_channel();
    let (tell, view) = watch::channel(first_view(VERSION, &places));
    let work = hands.work();
    let _overlay = Overlay::new(main, scene, own.clone(), touches, Arc::new(move || work.is_acting()));
    let engine = Engine {
        places,
        hands,
        own,
        stage,
        wishes: wished,
        touches: touched,
        view: tell.clone(),
    };
    let (ends, ended) = mpsc::channel();
    let run = move || {
        // What it holds lets go of the mouse and the keys on its way out.
        let _ = ends.send(panic::catch_unwind(panic::AssertUnwindSafe(|| engine.run())));
        // The windows go when nobody can tell them anything any more.
        drop(tell);
    };
    thread::Builder::new().name("engine".into()).spawn(run)?;
    freefall_ui::run(main, view, wishes, move || end(&ended));
    Ok(())
}

/// The way of the command line, and not the one AppKit takes: see
/// [`freefall::leave`].
fn end(engine: &mpsc::Receiver<thread::Result<io::Result<()>>>) {
    match engine.try_recv() {
        Ok(Ok(Ok(()))) => freefall::leave(0),
        // macOS tells the user, and offers to open Freefall again.
        Ok(Err(_)) => process::abort(),
        Ok(Ok(Err(why))) => eprintln!("Freefall has stopped: {why}"),
        Err(_) => eprintln!("Freefall did not end in time"),
    }
    freefall::leave(1)
}

fn places() -> Places {
    let app = NSBundle::mainBundle().bundlePath().to_string();
    let home = Env::from_process().home();
    Places {
        app: PathBuf::from(app),
        folder: home.join("Library/Application Support/Freefall"),
    }
}
