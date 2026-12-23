//! A tab is dragged to another place in a window of its own, which nobody sees
//! and which is busy just when the button goes down, as a terminal that draws
//! what is in the tab. The user keeps their pointer. Then others are gone to by
//! their names.
//!
//! `FREEFALL_MAC=1 cargo test -p freefall-hands --test tabs`
//!
//! It needs the permissions of the app, for the terminal that runs it.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    if std::env::args().any(|arg| arg == tabs::ARGUMENT) {
        tabs::show();
    } else {
        freefall_system::testing::on_this_mac("it drags a tab in a window of its own", ours::try_all);
    }
}

#[cfg(target_os = "macos")]
mod ours {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;
    use std::time::Instant;

    use freefall_hands::{Action, Brake, Layout, MacFrames, MacWorkspace, Order, Quartz, Runner, Scope, Target};
    use freefall_lines::{Button, Tab};
    use freefall_protocol::Mode;
    use freefall_system::{Desk, Mac, OwnWindows, Point};
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    struct Closing(Child);

    impl Drop for Closing {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    pub fn try_all() {
        let main = MainThreadMarker::new().unwrap();
        // AppKit says nothing of the windows to a program that is no app.
        NSApplication::sharedApplication(main);
        let (layout, _following) = Layout::follow(main);
        let desk: Arc<dyn Desk> = Arc::new(Mac);
        let itself = std::env::current_exe().unwrap();
        let mut program = Command::new(itself);
        let program = program.arg(crate::tabs::ARGUMENT).stdout(Stdio::piped());
        let mut program = Closing(program.spawn().unwrap());
        let mut says = BufReader::new(program.0.stdout.take().unwrap())
            .lines()
            .map(Result::unwrap);
        let process = desk.process(program.0.id() as i32).expect("it runs");
        let app = Target {
            name: "the window of the test".into(),
            shared: Some(process),
        };
        let scope = Scope {
            mode: Mode::Background,
            app: Some(app),
            sees_itself: false,
        };
        let mut runner = Runner::new(
            desk.clone(),
            OwnWindows::default(),
            Box::new(Quartz::new(desk.clone(), layout)),
            Box::new(MacWorkspace::new(desk.clone())),
            Box::new(MacFrames),
        );
        let brake = Brake::default();
        let mut run = |order| {
            let start = Instant::now();
            let done = runner.run(&order, &scope, &brake.ticket());
            assert!(done.is_ok(), "{done:?}");
            println!("{:>8.2?}", start.elapsed());
        };
        let mut next = || {
            let line = says.next().unwrap();
            println!("          {line}");
            let (tabs, places) = line.split_once(" at ").unwrap();
            let numbers: Vec<f64> = places.split(' ').map(|number| number.parse().unwrap()).collect();
            let places: Vec<Point> = numbers.chunks(2).map(|at| Point::new(at[0], at[1])).collect();
            (tabs.to_owned(), places)
        };
        let (tabs, places) = next();
        assert_eq!(tabs, "1234567");
        run(Order::Act(Action::Drag {
            from: places[1],
            to: places[6],
        }));
        let (tabs, places) = next();
        assert_eq!(tabs, "1345672", "the second one is the last one now, and not the third");
        run(Order::Act(Action::Drag {
            from: places[0],
            to: places[2],
        }));
        let (tabs, places) = next();
        assert_eq!(tabs, "3415672");
        // The same by hand: a move with the button down is no jump.
        for action in [
            Action::Move(places[1]),
            Action::HoldMouse(Button::Left),
            Action::Move(places[0]),
            Action::ReleaseMouse,
        ] {
            run(Order::Act(action));
        }
        assert_eq!(next().0, "4315672");
        // Each tab is a window of its own, with a bar of its own.
        let shown = || {
            let main = desk.elements(process.pid).element("AXMainWindow");
            main.expect("one of them").text("AXTitle")
        };
        for name in ["4", "2", "2"] {
            run(Order::Tab(Tab::Named(name.into())));
            assert_eq!(shown().as_deref(), Some(name));
        }
        println!("all of it works");
    }
}

#[cfg(target_os = "macos")]
mod tabs {
    use std::io::Write;
    use std::ptr::NonNull;
    use std::time::Duration;

    use block2::RcBlock;
    use dispatch2::{DispatchQueue, DispatchTime};
    use freefall_system::testing::app_behind;
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSBackingStoreType, NSEvent, NSEventMask, NSScreen, NSView, NSWindow, NSWindowOrderingMode, NSWindowStyleMask,
        NSWindowTabbingMode,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};

    pub const ARGUMENT: &str = "--tabs";

    /// How long it is busy when the button goes down, and until all that moves
    /// stands still again.
    const BUSY: Duration = Duration::from_millis(400);
    const SETTLES: Duration = Duration::from_millis(700);

    pub fn show() {
        let main = MainThreadMarker::new().unwrap();
        let app = app_behind(main);
        let windows: Vec<_> = ["1", "2", "3", "4", "5", "6", "7"]
            .map(|name| window(name, main))
            .into();
        windows[0].orderBack(None);
        for pair in windows.windows(2) {
            pair[0].addTabbedWindow_ordered(&pair[1], NSWindowOrderingMode::Above);
        }
        let first = windows[0].clone();
        later(move || say(&first));
        let first = windows[0].clone();
        let told = RcBlock::new(move |event: NonNull<NSEvent>| {
            std::thread::sleep(BUSY);
            let first = first.clone();
            later(move || say(&first));
            event.as_ptr()
        });
        // SAFETY: the block gives back the event it was given.
        let _monitor =
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown, &told) };
        app.run();
    }

    fn window(name: &str, main: MainThreadMarker) -> Retained<NSWindow> {
        // SAFETY: an ordinary window, released once by `Retained`.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                NSRect::new(NSPoint::new(20.0, 200.0), NSSize::new(1400.0, 200.0)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(&NSString::from_str(name));
        window.setTabbingMode(NSWindowTabbingMode::Preferred);
        window.setTabbingIdentifier(ns_string!("freefall"));
        window.setAlphaValue(0.0);
        window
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

    /// The tabs from left to right, and the middle of each on the screen.
    fn say(window: &NSWindow) {
        let group = window.tabGroup().unwrap();
        let shown = group.selectedWindow().unwrap();
        let names: String = group
            .windows()
            .iter()
            .map(|window| window.title().to_string())
            .collect();
        let mut tabs = vec![];
        // SAFETY: the frame around the content is there for as long as the window.
        collect(&unsafe { shown.contentView().unwrap().superview() }.unwrap(), &mut tabs);
        let height = NSScreen::screens(shown.mtm())
            .firstObject()
            .unwrap()
            .frame()
            .size
            .height;
        let mut places: Vec<_> = tabs
            .iter()
            .map(|tab| shown.convertRectToScreen(tab.convertRect_toView(tab.bounds(), None)))
            .map(|area| {
                (
                    area.origin.x + area.size.width / 2.0,
                    height - area.origin.y - area.size.height / 2.0,
                )
            })
            .collect();
        places.sort_by(|one, other| one.0.total_cmp(&other.0));
        let places: Vec<String> = places.iter().map(|(x, y)| format!("{x} {y}")).collect();
        println!("{names} at {}", places.join(" "));
        let _ = std::io::stdout().flush();
    }

    fn collect(view: &NSView, tabs: &mut Vec<Retained<NSView>>) {
        for view in view.subviews() {
            if view.class().name().to_string_lossy() == "NSTabButton" && !view.isHidden() {
                tabs.push(view.clone());
            }
            collect(&view, tabs);
        }
    }
}
