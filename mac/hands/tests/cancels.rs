//! What an app asks goes away, in dialogs that nobody sees. A window that asks
//! nothing gets no key. The user keeps their pointer and their keys.
//!
//! `FREEFALL_MAC=1 cargo test -p freefall-hands --test cancels`
//!
//! It needs the permissions of the app, for the terminal that runs it.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    let mut args = std::env::args().skip_while(|arg| arg != dialogs::ARGUMENT);
    match args.nth(1) {
        Some(scene) => dialogs::show(&scene),
        None => freefall_system::testing::on_this_mac("it opens dialogs that nobody sees", ours::try_all),
    }
}

#[cfg(target_os = "macos")]
mod ours {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;
    use std::time::Instant;

    use freefall_hands::{Action, Brake, Layout, MacFrames, MacWorkspace, Order, Quartz, Runner, Scope, Target};
    use freefall_protocol::Mode;
    use freefall_system::{Answer, App, Desk, Display, Handle, Mac, OwnWindows, Point, Process, Window};
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    struct Closing(Child);

    impl Drop for Closing {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// The Mac as it is, but with that app in front. It never is, for the user
    /// works in another one.
    struct Behind(i32);

    impl Desk for Behind {
        fn front(&self) -> Option<App> {
            Some(App {
                pid: self.0,
                name: "the window of the test".into(),
                bundle: None,
                path: None,
                program: None,
                in_dock: false,
            })
        }

        fn displays(&self) -> Vec<Display> {
            Mac.displays()
        }

        fn pointer(&self) -> Point {
            Mac.pointer()
        }

        fn windows(&self) -> Vec<Window> {
            Mac.windows()
        }

        fn hit(&self, at: Point) -> Option<u32> {
            Mac.hit(at)
        }

        fn in_menu_bar(&self, at: Point) -> Option<i32> {
            Mac.in_menu_bar(at)
        }

        fn apps(&self) -> Vec<App> {
            Mac.apps()
        }

        fn typing(&self) -> Answer<i32> {
            Mac.typing()
        }

        fn types_in_secret(&self) -> bool {
            Mac.types_in_secret()
        }

        fn process(&self, pid: i32) -> Option<Process> {
            Mac.process(pid)
        }

        fn elements(&self, pid: i32) -> Handle {
            Mac.elements(pid)
        }

        fn glance(&self, pid: i32) -> Handle {
            Mac.glance(pid)
        }
    }

    pub fn try_all() {
        // Nothing is said of one that has gone.
        const NO: &str = "nothing_to_cancel";
        const WRITTEN: &str = "nothing_to_cancel: there is something to write in what it asks";
        let main = MainThreadMarker::new().unwrap();
        // AppKit says nothing of the windows to a program that is no app.
        NSApplication::sharedApplication(main);
        for (scene, front, came, says) in [
            ("sheet", "AXSheet", &[""][..], "answered 1001"),
            ("alert", "AXDialog", &[""], "answered 1001"),
            // The app does not say which button is for that.
            ("no key", "AXSheet", &[""], "answered 1001"),
            ("field", "AXSheet", &[WRITTEN, ""], "answered 1001"),
            // There is none, and it goes with an Escape.
            ("no button", "AXSheet", &[""], "escape"),
            // The next key is the first that they get.
            ("window", "AXStandardWindow", &[NO, NO], "tab"),
            // It says so, as some without a title bar do, and has no such button.
            ("like a dialog", "AXDialog", &[NO, NO], "tab"),
        ] {
            let mut program = Command::new(std::env::current_exe().unwrap());
            let program = program.args([crate::dialogs::ARGUMENT, scene]).stdout(Stdio::piped());
            let mut program = Closing(program.spawn().unwrap());
            let mut says_next = BufReader::new(program.0.stdout.take().unwrap())
                .lines()
                .map(Result::unwrap);
            let (layout, _following) = Layout::follow(main);
            let pid = program.0.id() as i32;
            let desk: Arc<dyn Desk> = Arc::new(Behind(pid));
            let app = desk.elements(pid);
            let scope = Scope {
                mode: Mode::Background,
                app: Some(Target {
                    name: "the window of the test".into(),
                    shared: desk.process(pid),
                }),
                sees_itself: false,
            };
            let mut runner = Runner::new(
                desk.clone(),
                OwnWindows::default(),
                Box::new(Quartz::new(desk.clone(), layout)),
                Box::new(MacWorkspace::new(desk)),
                Box::new(MacFrames),
            );
            let brake = Brake::default();
            let mut run = |order| {
                let start = Instant::now();
                let done = runner.run(&order, &scope, &brake.ticket());
                let came = done.err().map_or(String::new(), |refused| refused.error.into_owned());
                println!("{:>8.2?} {scene} {came}", start.elapsed());
                came
            };
            assert_eq!(says_next.next().as_deref(), Some("there"));
            let window = app.element("AXFocusedWindow").or_else(|| app.element("AXMainWindow"));
            let window = window.expect(scene);
            let kind = window.text("AXSubrole").or_else(|| window.text("AXRole"));
            assert_eq!(kind.as_deref(), Some(front), "{scene}");
            for (any, came) in [false, true].into_iter().zip(came) {
                assert_eq!(run(Order::Cancel { any }), *came, "{scene}");
            }
            if says == "tab" {
                assert_eq!(run(Order::Act(Action::Press(vec!["tab"]))), "");
            }
            assert_eq!(says_next.next().as_deref(), Some(says), "{scene}");
        }
        println!("all of it works");
    }
}

#[cfg(target_os = "macos")]
mod dialogs {
    use std::io::Write;
    use std::ptr::{NonNull, null_mut};
    use std::thread;
    use std::time::Duration;

    use block2::RcBlock;
    use dispatch2::{DispatchQueue, DispatchTime};
    use freefall_system::testing::app_behind;
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly, extern_class, extern_methods, msg_send};
    use objc2_app_kit::{
        NSBackingStoreType, NSButton, NSEvent, NSEventMask, NSTextField, NSTextView, NSView, NSWindow,
        NSWindowAnimationBehavior, NSWindowStyleMask,
    };
    use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString, ns_string};

    pub const ARGUMENT: &str = "--dialog";

    /// Nobody would see it there, even if it showed.
    const NOWHERE: NSPoint = NSPoint::new(-30_000.0, -30_000.0);
    const SIZE: NSSize = NSSize::new(600.0, 300.0);
    /// Until all that moves stands still.
    const SETTLES: Duration = Duration::from_millis(1200);

    extern_class!(
        // SAFETY: that is what it is made of, and it is for the main thread.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        struct NSAlert;
    );

    impl NSAlert {
        extern_methods!(
            // SAFETY: these are its methods.
            #[unsafe(method(new))]
            #[unsafe(method_family = new)]
            fn new(main: MainThreadMarker) -> Retained<Self>;

            #[unsafe(method(setMessageText:))]
            #[unsafe(method_family = none)]
            fn asks(&self, text: &NSString);

            #[unsafe(method(addButtonWithTitle:))]
            #[unsafe(method_family = none)]
            fn button(&self, title: &NSString) -> Retained<NSButton>;

            #[unsafe(method(setAccessoryView:))]
            #[unsafe(method_family = none)]
            fn holds(&self, view: Option<&NSView>);

            #[unsafe(method(window))]
            #[unsafe(method_family = none)]
            fn window(&self) -> Retained<NSWindow>;

            #[unsafe(method(runModal))]
            #[unsafe(method_family = none)]
            fn run(&self) -> isize;
        );
    }

    pub fn show(scene: &str) {
        let main = MainThreadMarker::new().unwrap();
        let app = app_behind(main);
        let window = window(scene, main);
        let on = window.clone();
        // It takes every key, so that none of them makes a sound.
        let keys = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: it is there for as long as this.
            match unsafe { event.as_ref() }.keyCode() {
                48 => say("tab"),
                53 => {
                    say("escape");
                    let sheet = on.attachedSheet();
                    sheet.into_iter().for_each(|sheet| on.endSheet(&sheet));
                }
                other => say(&format!("key {other}")),
            }
            null_mut()
        });
        // SAFETY: the block gives back no event.
        let _monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &keys) };
        let alert = (!matches!(scene, "window" | "like a dialog")).then(|| alert(scene, main));
        match alert.clone() {
            // Its own loop keeps the main queue waiting.
            Some(alert) if scene == "alert" => {
                later(move || say(&format!("answered {}", alert.run())));
                thread::spawn(|| {
                    thread::sleep(2 * SETTLES);
                    say("there");
                });
            }
            alert => {
                let alert = alert.as_deref();
                alert.into_iter().for_each(|alert| hang(alert, &window));
                later(|| say("there"));
            }
        }
        app.run();
    }

    fn window(scene: &str, main: MainThreadMarker) -> Retained<NSWindow> {
        // SAFETY: an ordinary window, released once by `Retained`.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                NSRect::new(NOWHERE, SIZE),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        if scene == "like a dialog" {
            // SAFETY: it takes a text.
            let _: () = unsafe { msg_send![&window, setAccessibilitySubrole: ns_string!("AXDialog")] };
        }
        let text = NSTextView::initWithFrame(NSTextView::alloc(main), NSRect::new(NSPoint::new(0.0, 0.0), SIZE));
        window.contentView().unwrap().addSubview(&text);
        hide(&window);
        window.orderBack(None);
        // That brings it back to a screen.
        hide(&window);
        window
    }

    /// The buttons of an alert answer 1000, 1001 and so on.
    fn alert(scene: &str, main: MainThreadMarker) -> Retained<NSAlert> {
        let alert = NSAlert::new(main);
        alert.asks(ns_string!("Do you want to close this tab?"));
        alert.button(ns_string!("Terminate"));
        if scene != "no button" {
            let cancel = alert.button(ns_string!("Cancel"));
            if scene == "no key" {
                cancel.setKeyEquivalent(ns_string!(""));
            }
        }
        if scene == "field" {
            let field = NSTextField::textFieldWithString(ns_string!("a name"), main);
            field.setFrameSize(NSSize::new(200.0, 24.0));
            alert.holds(Some(&field));
        }
        hide(&alert.window());
        alert
    }

    fn hang(alert: &NSAlert, on: &NSWindow) {
        // One that an Escape ended has no answer of a button.
        let answered = RcBlock::new(|answer: isize| {
            if answer >= 1000 {
                say(&format!("answered {answer}"));
            }
        });
        // SAFETY: the block takes what the answer is, a number.
        let _: () = unsafe { msg_send![alert, beginSheetModalForWindow: on, completionHandler: &*answered] };
        hide(&alert.window());
    }

    fn hide(window: &NSWindow) {
        window.setAlphaValue(0.0);
        window.setIgnoresMouseEvents(true);
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);
        window.setFrameOrigin(NOWHERE);
    }

    fn later(then: impl FnOnce() + 'static) {
        struct OnMain<F>(F);
        // SAFETY: it is made and run on the main thread.
        unsafe impl<F> Send for OnMain<F> {}
        let then = OnMain(then);
        let settled = DispatchTime::try_from(SETTLES).unwrap();
        let _ = DispatchQueue::main().after(settled, move || {
            let OnMain(then) = { then };
            then();
        });
    }

    fn say(line: &str) {
        println!("{line}");
        let _ = std::io::stdout().flush();
    }
}
