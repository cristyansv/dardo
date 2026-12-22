//! The windows over this Mac's screen, for some seconds: what only the window
//! server knows. The pointer stays where it is, and what is pressed goes
//! straight to this process.
//!
//! `FREEFALL_MAC=1 cargo test -p freefall-stage --test mac`

#[cfg(target_os = "macos")]
mod appkit;

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    if std::env::var_os("FREEFALL_MAC").is_none() {
        println!("left out: it shows windows over the screen (FREEFALL_MAC=1 runs it)");
    } else if is_locked() {
        println!("left out: the screen is locked, and nothing is shown over that");
    } else {
        stage::try_all();
    }
}

#[cfg(target_os = "macos")]
fn is_locked() -> bool {
    use objc2_core_foundation::{CFBoolean, CFRetained, CFString, CFType};
    let session = objc2_core_graphics::CGSessionCopyCurrentDictionary();
    // SAFETY: its keys are strings, and its values are some object.
    let session = session.map(|session| unsafe {
        CFRetained::cast_unchecked::<objc2_core_foundation::CFDictionary<CFString, CFType>>(session)
    });
    let locked = session.and_then(|session| session.get(&CFString::from_static_str("CGSSessionScreenIsLocked")));
    locked.is_some_and(|locked| locked.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool))
}

#[cfg(target_os = "macos")]
mod stage {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use freefall_lines::{Parsed, parse_line};
    use freefall_protocol::Label;
    use freefall_stage::{Choices, Landing, Overlay, Stage, Touch};
    use freefall_system::{Desk, EVENT_TAG, Mac, OwnWindows, Point};
    use objc2::MainThreadMarker;
    use objc2::rc::{Retained, autoreleasepool};
    use objc2_app_kit::{
        NSAccessibility, NSApplication, NSApplicationActivationPolicy, NSEventMask, NSWindow, NSWorkspace,
    };
    use objc2_core_foundation::{CGPoint, CGRect};
    use objc2_core_graphics::{CGEvent, CGEventField, CGEventType, CGMouseButton};
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode};
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    use crate::appkit::{parts_of, text_in, windows, words};

    const ANSWER: isize = 999;
    const COMPANION: isize = 1000;
    const CATCHER: isize = 1001;

    struct World {
        marker: MainThreadMarker,
        app: Retained<NSApplication>,
        stage: Stage,
        _overlay: Overlay,
        touches: UnboundedReceiver<Touch>,
        pointer: Point,
    }

    pub fn try_all() {
        let marker = MainThreadMarker::new().unwrap();
        let mut world = World::new(marker);
        let in_front = app_in_front();
        world.only_the_pill_takes_a_click();
        world.only_the_user_presses_it();
        world.nothing_runs_at_rest();
        world.an_answer_gives_the_keyboard_back();
        assert_eq!(Mac.pointer(), world.pointer, "the pointer never moved");
        assert_eq!(app_in_front(), in_front, "Freefall never comes to the front");
        println!("all of it works");
    }

    impl World {
        fn new(marker: MainThreadMarker) -> World {
            let app = NSApplication::sharedApplication(marker);
            app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
            app.finishLaunching();
            let (stage, scenes) = Stage::new(Choices::default(), Instant::now());
            let (touch, touches) = unbounded_channel();
            World {
                marker,
                app,
                stage,
                _overlay: Overlay::new(marker, scenes, OwnWindows::default(), touch, Arc::new(|| false)),
                touches,
                pointer: Mac.pointer(),
            }
        }

        /// As the app does, for so long.
        fn run(&self, lasts: Duration) {
            let until = NSDate::dateWithTimeIntervalSinceNow(lasts.as_secs_f64());
            let next = || {
                // SAFETY: the mode is a constant.
                let mode = unsafe { NSDefaultRunLoopMode };
                let any = NSEventMask::Any;
                let event = self
                    .app
                    .nextEventMatchingMask_untilDate_inMode_dequeue(any, Some(&until), mode, true);
                event.map(|event| self.app.sendEvent(&event)).is_some()
            };
            while autoreleasepool(|_| next()) {}
        }

        fn window_at(&self, level: isize) -> Retained<NSWindow> {
            let mut windows = windows(self.marker).into_iter();
            let window = windows.find(|window| window.level() == level);
            window.unwrap_or_else(|| panic!("no window at {level}"))
        }

        /// From how the screen counts, or into it: both begin at the other's
        /// end.
        fn turned(&self, place: CGPoint) -> CGPoint {
            let main = Mac.displays()[0].area;
            CGPoint::new(place.x, main.h - place.y)
        }

        fn middle(&self, area: CGRect) -> Point {
            let CGRect { origin, size } = area;
            let middle = self.turned(CGPoint::new(origin.x + size.width / 2.0, origin.y + size.height / 2.0));
            Point::new(middle.x, middle.y)
        }

        /// The window that gets a click there.
        fn window_under(&self, place: Point) -> isize {
            let place = self.turned(CGPoint::new(place.x, place.y));
            NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(place, 0, self.marker)
        }

        fn click(&self, window: &NSWindow, at: Point, tag: i64) {
            for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
                let event = CGEvent::new_mouse_event(None, kind, CGPoint::new(at.x, at.y), CGMouseButton::Left);
                let number = window.windowNumber() as i64;
                for (field, value) in [
                    (CGEventField::EventSourceUserData, tag),
                    (CGEventField::MouseEventWindowUnderMousePointer, number),
                    (
                        CGEventField::MouseEventWindowUnderMousePointerThatCanHandleThisEvent,
                        number,
                    ),
                ] {
                    CGEvent::set_integer_value_field(event.as_deref(), field, value);
                }
                CGEvent::post_to_pid(std::process::id() as i32, event.as_deref());
            }
            self.run(Duration::from_millis(300));
        }

        fn only_the_pill_takes_a_click(&mut self) {
            self.stage.label(Label::Working, Instant::now());
            self.run(Duration::from_millis(500));
            // The pointer does not go to the button, so the button comes. The
            // second time it has turned over at the edge of the display.
            let mut tip = self.pointer.moved(24.0, 20.0);
            for _ in 0..2 {
                let pill = parts_of(&*self.window_at(COMPANION).contentView().unwrap());
                let stop = parts_of(&*pill[0]).remove(0);
                assert_eq!(words(&stop), "Stop task");
                let stop = self.middle(stop.accessibilityFrame());
                tip = tip.moved(self.pointer.x - stop.x, self.pointer.y - stop.y);
                self.stage.fly(tip, Instant::now());
                self.run(Duration::from_millis(1500));
            }
            let catcher = self.window_at(CATCHER).windowNumber();
            assert_eq!(self.window_under(self.pointer), catcher);
            let beside = self.window_under(self.pointer.moved(0.0, 60.0));
            let ours: Vec<isize> = windows(self.marker)
                .iter()
                .map(|window| window.windowNumber())
                .collect();
            assert!(!ours.contains(&beside), "a click beside it is for the app there");
        }

        fn only_the_user_presses_it(&mut self) {
            let catcher = self.window_at(CATCHER);
            self.click(&catcher, self.pointer, EVENT_TAG);
            assert_eq!(self.touches.try_recv().ok(), None, "Freefall pressed it");
            self.click(&catcher, self.pointer, 0);
            assert_eq!(self.touches.try_recv().ok(), Some(Touch::Stop));
        }

        fn nothing_runs_at_rest(&self) {
            self.run(Duration::from_secs(1));
            let before = worked();
            self.run(Duration::from_secs(3));
            let worked = worked() - before;
            println!("{worked:>8.2?}  of work in 3 s with the pill, at rest");
            assert!(worked < Duration::from_millis(50));
        }

        fn an_answer_gives_the_keyboard_back(&mut self) {
            self.stage.label(Label::Listening, Instant::now());
            let Some(Parsed::Command(line)) = parse_line("answer \"It is done.\"", None, None, 0, None, false) else {
                unreachable!()
            };
            let landing = Landing::find(&Mac, &line, None, None, None, |_| Vec::new());
            self.stage.draw(landing, Instant::now()).unwrap();
            self.run(Duration::from_millis(500));
            let card = self.window_at(ANSWER);
            let text = text_in(&card.contentView().unwrap()).unwrap();
            let area = card.convertRectToScreen(text.convertRect_toView(text.bounds(), None));
            self.click(&card, self.middle(area), 0);
            assert!(card.isKeyWindow(), "to copy a part of it");
            self.stage.label(Label::Working, Instant::now());
            self.run(Duration::from_millis(300));
            assert!(!card.isKeyWindow() && card.isVisible());
        }
    }

    fn app_in_front() -> Option<i32> {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication();
        app.map(|app| app.processIdentifier())
    }

    /// How long this process has used a processor.
    fn worked() -> Duration {
        let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: there is room for one.
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut time) };
        Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
    }
}
