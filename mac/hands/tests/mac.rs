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
    } else {
        freefall_system::testing::on_this_mac("it clicks and types in a window of its own", hands::try_all);
    }
}

#[cfg(target_os = "macos")]
mod hands {
    use std::sync::Arc;
    use std::time::Instant;

    use freefall_hands::{
        Action, Brake, Done, Layout, MacFrames, MacWorkspace, Order, Quartz, Refusal, Runner, Scope, Takeover, Tap,
        Target,
    };
    use freefall_lines::Button;
    use freefall_protocol::Mode;
    use freefall_system::{Desk, Handle, Mac, OwnWindows, Point, Rect};
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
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
        // AppKit says nothing of the windows to a program that is no app.
        NSApplication::sharedApplication(main);
        let (layout, _following) = Layout::follow(main);
        let desk: Arc<dyn Desk> = Arc::new(Mac);
        let window = Window::open();
        let area = at_rest(&*desk, window.pid());
        let runner = Runner::new(
            desk.clone(),
            OwnWindows::default(),
            Box::new(Quartz::new(desk.clone(), layout)),
            Box::new(MacWorkspace::new(desk.clone())),
            Box::new(MacFrames),
        );
        let mut world = World {
            app: desk.elements(window.pid()),
            area,
            window,
            desk,
            runner,
            brake: Brake::default(),
        };
        let pointer = world.desk.pointer();
        let in_front = world.desk.front();
        world.a_button_is_pressed();
        world.a_field_is_written_in();
        world.what_stays_in_its_field_was_not_sent();
        world.a_pick_is_there_for_the_next_line();
        world.events_reach_the_window_as_they_were_meant();
        world.the_wheel_turns_as_far_as_it_was_meant();
        assert_eq!(world.desk.pointer(), pointer, "the pointer never moved");
        assert_eq!(world.desk.front(), in_front, "its app never came to the front");
        the_user_takes_over(&*world.desk);
        println!("all of it works");
    }

    impl World {
        fn scope(&self) -> Scope {
            let pid = self.window.pid();
            let app = Target {
                name: "the window of the test".into(),
                shared: Some(self.desk.process(pid).expect("it runs")),
            };
            Scope {
                mode: Mode::Background,
                app: Some(app),
                sees_itself: false,
            }
        }

        fn act(&mut self, action: Action) -> Result<Done, Refusal> {
            let (start, scope) = (Instant::now(), self.scope());
            let order = Order::Act(action);
            let done = self.runner.run(&order, &scope, &self.brake.ticket());
            let Order::Act(action) = order else { unreachable!() };
            println!("{:>8.2?}  {action:?}", start.elapsed());
            done
        }

        /// The middle of the element with that name, once there is one.
        fn middle_of(&self, name: &str) -> Point {
            for _ in 0..50 {
                let windows = self.app.windows();
                let elements = windows.first().map(all_in).unwrap_or_default();
                let mut facts = elements.iter().filter_map(|element| element.facts());
                let named = facts.find(|facts| facts.title == name || facts.label == name);
                if let Some(area) = named.and_then(|facts| facts.area).filter(|area| area.h > 1.0) {
                    return area.center();
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            panic!("no {name} in the window")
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

        /// A Return does nothing in that field. It gets it through accessibility,
        /// so the window hears of no key.
        fn what_stays_in_its_field_was_not_sent(&mut self) {
            let (start, scope) = (Instant::now(), self.scope());
            let order = Order::Act(Action::Press(vec!["return"]));
            let sent = self.runner.run_to_send(&order, &scope, &self.brake.ticket());
            println!("{:>8.2?}  a Return that sends nothing", start.elapsed());
            assert_eq!(sent.unwrap_err().error, "still_there");
        }

        /// A form keeps what was picked only once the menu has closed.
        fn a_pick_is_there_for_the_next_line(&mut self) {
            let (colour, save) = (self.middle_of("Colour"), self.middle_of("Save"));
            for name in ["Blue", "Red"] {
                self.click(colour, Button::Left, 1);
                let item = self.middle_of(name);
                self.click(item, Button::Left, 1);
                self.click(save, Button::Left, 1);
                assert_eq!(self.window.next(), format!("saved {name}"));
            }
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
            drag.extend(["drag"; 10]);
            drag.push("up 1");
            expect(Action::Drag { from, to }, &drag);
            expect(Action::Press(vec!["shift", "a"]), &["key \"A\" shift"]);
            expect(Action::Press(vec!["cmd", "+"]), &["key \"+\" cmd"]);
            expect(Action::Press(vec!["escape"]), &["key \"\\u{1b}\" "]);
        }

        /// In 8 turns, and macOS makes one of those that a busy app has not taken yet.
        fn the_wheel_turns_as_far_as_it_was_meant(&mut self) {
            let Rect { x, y, h, .. } = self.area;
            let at = Point::new(x + 40.0, y + h - 40.0);
            let (by, reach) = ((0.0, 64.0), None);
            self.act(Action::Scroll { at, by, reach }).unwrap();
            assert_eq!(self.window.next(), "move");
            let mut left = 64;
            while left > 0 {
                let turn = self.window.next();
                let down = turn
                    .strip_prefix("scroll 0 -")
                    .and_then(|down| down.parse::<i32>().ok());
                left -= down.unwrap_or_else(|| panic!("{turn}"));
            }
            assert_eq!(left, 0);
        }
    }

    /// Whatever it is in.
    fn all_in(element: &Handle) -> Vec<Handle> {
        let children = element.children();
        let deeper = children.iter().flat_map(all_in);
        children.iter().cloned().chain(deeper).collect()
    }

    /// Where the window of that process is, once it has opened: it grows while
    /// it does.
    fn at_rest(desk: &dyn Desk, pid: i32) -> Rect {
        let area = || {
            desk.windows()
                .into_iter()
                .find(|shown| shown.pid == pid)
                .map(|shown| shown.area)
        };
        let mut before = None;
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            match area() {
                Some(now) if before == Some(now) => return now,
                now => before = now,
            }
        }
        panic!("the window does not show")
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
