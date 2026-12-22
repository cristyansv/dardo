//! The hands on this Mac, with a window of their own to act in: nothing else
//! gets a click or a key, and the pointer stays where it is.
//!
//! `FREEFALL_MAC=1 cargo test -p freefall-hands --test mac`
//!
//! It needs the permissions of the app, for the terminal that runs it.

#[cfg(target_os = "macos")]
mod window;

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    if std::env::args().any(|arg| arg == window::ARGUMENT) {
        window::show();
    } else if std::env::var_os("FREEFALL_MAC").is_none() {
        println!("left out: it acts on this Mac (FREEFALL_MAC=1 runs it)");
    } else if is_locked() {
        println!("left out: the screen is locked, and no app says what is in its windows");
    } else {
        hands::try_all();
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
mod hands {
    use std::sync::Arc;
    use std::time::Instant;

    use freefall_hands::{
        Action, Brake, Button, Done, Layout, MacWorkspace, Order, Quartz, Refusal, Runner, Scope, Takeover, Tap, Target,
    };
    use freefall_protocol::Mode;
    use freefall_system::{Desk, Handle, Mac, OwnWindows, Point, Rect};
    use objc2::MainThreadMarker;
    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::{CGEvent, CGEventTapLocation, CGEventType, CGMouseButton};

    use crate::window::Window;

    struct World {
        window: Window,
        desk: Arc<dyn Desk>,
        app: Handle,
        area: Rect,
        runner: Runner,
        brake: Brake,
    }

    pub fn try_all() {
        let main = MainThreadMarker::new().unwrap();
        let (layout, _following) = Layout::follow(main);
        let desk: Arc<dyn Desk> = Arc::new(Mac);
        let window = Window::open();
        let area = (0..200).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            let windows = desk.windows().into_iter();
            windows
                .filter(|shown| shown.pid == window.pid())
                .map(|shown| shown.area)
                .next()
        });
        let runner = Runner::new(
            desk.clone(),
            OwnWindows::default(),
            Box::new(Quartz::new(desk.clone(), layout)),
            Box::new(MacWorkspace::new(desk.clone())),
        );
        let mut world = World {
            app: desk.elements(window.pid()),
            area: area.expect("the window shows"),
            window,
            desk,
            runner,
            brake: Brake::default(),
        };
        let pointer = world.desk.pointer();
        world.a_button_is_pressed();
        world.a_field_is_written_in();
        world.events_reach_the_window_as_they_were_meant();
        assert_eq!(world.desk.pointer(), pointer, "the pointer never moved");
        the_user_takes_over(&*world.desk);
        println!("all of it works");
    }

    impl World {
        fn act(&mut self, action: Action) -> Result<Done, Refusal> {
            let pid = self.window.pid();
            let app = Target {
                name: "the window of the test".into(),
                shared: Some(self.desk.process(pid).expect("it runs")),
                alone: true,
            };
            let scope = Scope {
                mode: Mode::Background,
                app: Some(app),
            };
            let start = Instant::now();
            let order = Order::Act(action);
            let done = self.runner.run(&order, &scope, &self.brake.ticket());
            let Order::Act(action) = order else { unreachable!() };
            println!("{:>8.2?}  {action:?}", start.elapsed());
            done
        }

        /// The middle of the element with that name.
        fn middle_of(&self, name: &str) -> Point {
            let windows = self.app.windows();
            let elements = windows.first().map(|window| window.children()).unwrap_or_default();
            let facts: Vec<_> = elements.iter().filter_map(|element| element.facts()).collect();
            let named = facts.iter().find(|facts| facts.title == name || facts.label == name);
            let named = named.unwrap_or_else(|| panic!("no {name} in {facts:#?}"));
            named.area.unwrap().center()
        }

        fn text_of(&self, name: &str) -> String {
            let element = self.app.at(self.middle_of(name)).unwrap();
            element.value().unwrap_or_default()
        }

        fn click(&mut self, at: Point, button: Button, count: u8) {
            self.act(Action::Click { at, button, count }).unwrap();
        }

        fn a_button_is_pressed(&mut self) {
            let button = self.middle_of("Count");
            self.click(button, Button::Left, 1);
            self.click(button, Button::Left, 1);
            assert_eq!(self.window.next(), "count 1");
            assert_eq!(self.window.next(), "count 2");
        }

        fn a_field_is_written_in(&mut self) {
            let field = self.middle_of("Name");
            self.click(field, Button::Left, 1);
            self.act(Action::Type("año 🍎".into())).unwrap();
            assert_eq!(self.text_of("Name"), "año 🍎");
            self.act(Action::Press(vec!["cmd", "a"])).unwrap();
            self.act(Action::Type("Ann".into())).unwrap();
            assert_eq!(self.text_of("Name"), "Ann");
        }

        fn events_reach_the_window_as_they_were_meant(&mut self) {
            let Rect { x, y, w, h } = self.area;
            let (from, to) = (
                Point::new(x + 40.0, y + h - 40.0),
                Point::new(x + w - 40.0, y + h - 40.0),
            );
            let mut expect = |action: Action, events: &[&str]| {
                self.act(action).unwrap();
                for event in events {
                    assert_eq!(self.window.next(), *event);
                }
            };
            let (button, count) = (Button::Left, 2);
            let twice = ["move", "down 1 at 40 40", "up 1", "down 2 at 40 40", "up 2"];
            expect(
                Action::Click {
                    at: from,
                    button,
                    count,
                },
                &twice,
            );
            let (button, count) = (Button::Right, 1);
            expect(
                Action::Click {
                    at: from,
                    button,
                    count,
                },
                &["move", "right down 1 at 40 40", "right up 1"],
            );
            let mut drag = vec!["move", "down 1 at 40 40"];
            drag.extend(["drag"; 8]);
            drag.push("up 1");
            expect(Action::Drag { from, to }, &drag);
            let (across, down) = (0, -3);
            expect(Action::Scroll { at: from, across, down }, &["move", "scroll 0 -3"]);
            expect(Action::Press(vec!["shift", "a"]), &["key \"A\" shift"]);
            expect(Action::Press(vec!["cmd", "+"]), &["key \"+\" cmd"]);
            expect(Action::Press(vec!["escape"]), &["key \"\\u{1b}\" "]);
        }
    }

    /// Moves of the pointer to where it already is, as if from the user's hand.
    fn the_user_takes_over(desk: &dyn Desk) {
        let brake = Brake::default();
        let (tap, mut heard) = Tap::start(brake.clone()).unwrap();
        tap.heed(true);
        let ticket = brake.ticket();
        let start = Instant::now();
        for _ in 0..3 {
            let Point { x, y } = desk.pointer();
            let moved = CGEvent::new_mouse_event(None, CGEventType::MouseMoved, CGPoint { x, y }, CGMouseButton::Left);
            CGEvent::post(CGEventTapLocation::HIDEventTap, moved.as_deref());
        }
        assert!(!ticket.rest(std::time::Duration::from_secs(2)), "nobody heard the user");
        println!("{:>8.2?}  the hands stop", start.elapsed());
        assert_eq!(heard.blocking_recv(), Some(Takeover::Interrupt));
    }
}
