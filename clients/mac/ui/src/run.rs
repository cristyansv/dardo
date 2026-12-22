//! The program, from its start to its end.

use std::cell::Cell;
use std::ptr::{self, NonNull};
use std::rc::Rc;

use block2::RcBlock;
use freefall_app::{View, Wish};
use freefall_system::spawn_on_main;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSApplicationTerminateReply, NSEvent,
    NSEventMask,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes, NSTimer};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

use crate::app::App;
use crate::host::Host;
use crate::this_mac::ThisMac;

/// How long the app may take to put everything back, in seconds.
const PATIENCE: f64 = 3.0;

/// The app's windows, until the user quits. On the main thread. `last` comes
/// after everything else, and then AppKit ends the program.
pub fn run(
    mtm: MainThreadMarker,
    view: watch::Receiver<View>,
    wishes: UnboundedSender<Wish>,
    last: impl Fn() + 'static,
) {
    run_on(Rc::new(ThisMac::new(mtm)), view, wishes, last, mtm);
}

pub fn run_on(
    host: Rc<dyn Host>,
    mut view: watch::Receiver<View>,
    wishes: UnboundedSender<Wish>,
    last: impl Fn() + 'static,
    mtm: MainThreadMarker,
) {
    let program = NSApplication::sharedApplication(mtm);
    // In the menu bar, not in the Dock.
    program.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let app = App::new(host, wishes, mtm);
    let delegate = Delegate::new(app.clone(), Box::new(last), mtm);
    program.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    program.setMainMenu(Some(&app.menu()));
    see_keys(app.clone());
    let program_ends = delegate.clone();
    spawn_on_main(mtm, async move {
        loop {
            let now = view.borrow_and_update().clone();
            app.hear(now);
            if view.changed().await.is_err() {
                break program_ends.app_is_gone();
            }
        }
    });
    program.run();
}

/// Those that go down in our windows, before any of them.
fn see_keys(app: Rc<App>) {
    let see = RcBlock::new(move |event: NonNull<NSEvent>| {
        // SAFETY: it lives for as long as this runs.
        match app.key_down(unsafe { event.as_ref() }) {
            true => ptr::null_mut(),
            false => event.as_ptr(),
        }
    });
    // SAFETY: AppKit calls it on this thread, the main one, and gets the event
    // it gave or none.
    unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &see) };
}

/// How far the program is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Runs,
    /// The user has quit, and the app puts everything back.
    Ends,
    /// The app is gone.
    Over,
}

struct Ivars {
    app: Rc<App>,
    stage: Cell<Stage>,
    last: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationShouldTerminate:))]
        fn should_end(&self, program: &NSApplication) -> NSApplicationTerminateReply {
            self.quit(program)
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn ends(&self, _: &NSNotification) {
            (self.ivars().last)();
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn is_opened_again(&self, _: &NSApplication, _: bool) -> bool {
            self.ivars().app.open_again();
            false
        }

        #[unsafe(method(applicationDidBecomeActive:))]
        fn is_active(&self, _: &NSNotification) {
            self.ivars().app.came_to_the_front();
        }
    }
);

impl Delegate {
    fn new(app: Rc<App>, last: Box<dyn Fn()>, mtm: MainThreadMarker) -> Retained<Delegate> {
        let stage = Cell::new(Stage::Runs);
        let delegate = Delegate::alloc(mtm).set_ivars(Ivars { app, stage, last });
        // SAFETY: `init` of an NSObject.
        unsafe { msg_send![super(delegate), init] }
    }

    fn quit(&self, program: &NSApplication) -> NSApplicationTerminateReply {
        let Ivars { app, stage, .. } = self.ivars();
        if stage.get() == Stage::Over {
            return NSApplicationTerminateReply::TerminateNow;
        }
        stage.set(Stage::Ends);
        app.end();
        let program = program.retain();
        let end = RcBlock::new(move |_| program.replyToApplicationShouldTerminate(true));
        // SAFETY: the timer runs on this thread, the main one. AppKit waits in
        // a mode of its own, which is one of the common ones.
        unsafe {
            let timer = NSTimer::timerWithTimeInterval_repeats_block(PATIENCE, false, &end);
            NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        }
        NSApplicationTerminateReply::TerminateLater
    }

    fn app_is_gone(&self) {
        let program = NSApplication::sharedApplication(self.mtm());
        match self.ivars().stage.replace(Stage::Over) {
            Stage::Ends => program.replyToApplicationShouldTerminate(true),
            Stage::Runs | Stage::Over => program.terminate(None),
        }
    }
}
