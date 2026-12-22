//! What is open over the app in front, on this Mac. It reads the icons in the
//! menu bar, opens the Control Center for a moment and changes nothing in it.
//!
//! `FREEFALL_MAC=1 cargo test -p freefall-eyes --test on_top`
//!
//! It needs the permissions of the app, for the terminal that runs it.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    freefall_system::testing::on_this_mac("it opens the Control Center for a moment", on_top::try_all);
}

#[cfg(target_os = "macos")]
mod on_top {
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use freefall_eyes::{Scope, search, under};
    use freefall_protocol::brain::AxElement;
    use freefall_system::testing::app_behind;
    use freefall_system::{Desk, Mac, Mapping, Point};
    use objc2::MainThreadMarker;

    const CENTER: &str = "com.apple.controlcenter";
    /// More than it takes on any Mac.
    const LONG: Duration = Duration::from_secs(3);

    pub fn try_all() {
        // Only an app is told which window takes a click.
        let _app = app_behind(MainThreadMarker::new().unwrap());
        let desk: &dyn Desk = &Mac;
        let display = desk.displays().remove(0);
        let world = World {
            desk,
            picture: display.picture_of(display.area, 1280),
            scope: Scope::Screen {
                front: desk.front().map(|app| app.pid),
            },
        };
        let icon = world.every_icon_is_what_a_click_on_it_presses();
        world.what_the_control_center_shows_is_found_and_is_its_own(icon);
        println!("all of it works");
    }

    struct World<'a> {
        desk: &'a dyn Desk,
        picture: Mapping,
        scope: Scope,
    }

    /// Closed again, whatever happens.
    struct Open<'a>(&'a World<'a>, Point);

    impl Drop for Open<'_> {
        fn drop(&mut self) {
            if self.0.shows_the_control_center() {
                self.0.press(self.1);
            }
        }
    }

    impl World<'_> {
        fn found(&self) -> Vec<AxElement> {
            search(self.desk, self.scope, self.picture)
        }

        fn middle(&self, of: &AxElement) -> Point {
            self.picture
                .on_screen((of.x + of.w / 2) as f64, (of.y + of.h / 2) as f64)
        }

        fn names(of: &AxElement) -> [Option<&str>; 2] {
            [of.title.as_deref(), of.label.as_deref()]
        }

        fn is_pressed_there(&self, element: &AxElement) -> bool {
            let pressed = under(self.desk, self.scope, self.middle(element), self.picture);
            pressed.is_some_and(|pressed| Self::names(&pressed) == Self::names(element))
        }

        fn press(&self, at: Point) {
            let app = self.desk.app_at(at, 0).expect("the app of the icon");
            let there = self.desk.elements(app).at(at).expect("the icon");
            let mut outwards = there.outwards().map(|(element, _)| element);
            let icon = outwards.find(|element| element.can("AXPress")).expect("the icon");
            icon.perform("AXPress");
        }

        fn shows_the_control_center(&self) -> bool {
            let center = self.desk.app(CENTER).expect("it runs").pid;
            let windows = self.desk.windows();
            windows.iter().any(|window| window.pid == center && !window.is_icon())
        }

        /// The icon of the Control Center.
        fn every_icon_is_what_a_click_on_it_presses(&self) -> Point {
            let mut times: Vec<_> = (0..11).map(|_| time(|| drop(self.found()))).collect();
            times.sort();
            let mut icons = self.found();
            println!("a search of {} elements: {:.1?}", icons.len(), times[times.len() / 2]);
            icons.retain(|found| found.role == "AXMenuBarItem");
            println!("{} icons in the menu bar", icons.len());
            for icon in &icons {
                assert!(self.is_pressed_there(icon), "{icon:?}");
            }
            let is_it = |icon: &&AxElement| icon.id.as_deref() == Some("controlcenter");
            self.middle(icons.iter().find(is_it).expect("the Control Center has an icon"))
        }

        fn what_the_control_center_shows_is_found_and_is_its_own(&self, icon: Point) {
            assert!(!self.shows_the_control_center(), "somebody uses it");
            let pressed = Instant::now();
            self.press(icon);
            let open = Open(self, icon);
            let switches = loop {
                let mut found = self.found();
                found.retain(|found| found.layer.is_some() && found.role == "AXCheckBox");
                if !found.is_empty() {
                    break found;
                }
                assert!(pressed.elapsed() < LONG, "nothing of it is found");
                sleep(Duration::from_millis(10));
            };
            println!(
                "{} switches found {:.0?} after the press",
                switches.len(),
                pressed.elapsed()
            );
            let center = self.desk.app(CENTER).unwrap().pid;
            for switch in &switches {
                assert_eq!(switch.dialog, None, "it asks nothing");
                assert!(self.is_pressed_there(switch), "{switch:?}");
                assert_eq!(self.desk.app_at(self.middle(switch), 0), Some(center));
            }
            drop(open);
            let closing = Instant::now();
            while self.shows_the_control_center() {
                assert!(closing.elapsed() < LONG, "it stays open");
                sleep(Duration::from_millis(10));
            }
        }
    }

    fn time(what: impl FnOnce()) -> Duration {
        let start = Instant::now();
        what();
        start.elapsed()
    }
}
