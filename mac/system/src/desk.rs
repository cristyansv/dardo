//! What is on the Mac's desk now: its screens, the pointer, the windows and
//! the apps they belong to.

use std::path::PathBuf;

use crate::element::{Answer, Handle};
use crate::place::{Display, Point, Rect};
use crate::process::Process;

/// Everything here is as it is at that moment, from any thread.
pub trait Desk: Send + Sync {
    /// The main one first.
    fn displays(&self) -> Vec<Display>;
    fn pointer(&self) -> Point;
    /// The windows on the screens on every layer, the front one first: also
    /// the Dock, menus and banners.
    fn windows(&self) -> Vec<Window>;
    /// The number of the window that a click at that place reaches. It goes
    /// through some, such as one that only draws over the whole screen.
    fn hit(&self, at: Point) -> Option<u32>;
    fn apps(&self) -> Vec<App>;
    /// The app whose menu bar shows.
    fn front(&self) -> Option<App>;
    /// The app that gets what is typed: often another than the one in front,
    /// since a panel can open over that. On some Macs the system never says.
    fn typing(&self) -> Answer<i32>;
    /// What is typed is for nobody else to read, as in a password field.
    fn types_in_secret(&self) -> bool;
    fn process(&self, pid: i32) -> Option<Process>;
    /// The root of an app's elements.
    fn elements(&self, pid: i32) -> Handle;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub id: u32,
    pub pid: i32,
    /// The name of its app; "Window Server" for the menu bar.
    pub owner: String,
    /// 0 is that of ordinary windows; what floats over them is higher.
    pub layer: i64,
    pub area: Rect,
    pub alpha: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub pid: i32,
    pub name: String,
    /// Such as "com.apple.Safari".
    pub bundle: Option<String>,
    pub path: Option<PathBuf>,
    /// The name of its program file.
    pub program: Option<String>,
    /// It has a place in the Dock.
    pub in_dock: bool,
}

impl dyn Desk + '_ {
    pub fn display_at(&self, point: Point) -> Option<Display> {
        self.displays().into_iter().find(|display| display.area.contains(point))
    }

    /// By bundle id, by name or by program, in any case.
    pub fn app(&self, wanted: &str) -> Option<App> {
        let wanted = wanted.to_lowercase();
        let is = |name: Option<&str>| name.is_some_and(|name| name.to_lowercase() == wanted);
        let apps = self.apps();
        let by = |matches: &dyn Fn(&App) -> bool| apps.iter().find(|app| matches(app)).cloned();
        by(&|app| is(app.bundle.as_deref()))
            .or_else(|| by(&|app| is(Some(&app.name))))
            .or_else(|| by(&|app| is(app.program.as_deref())))
    }

    /// What a click at that place reaches.
    pub fn clicked(&self, at: Point) -> Option<Window> {
        let hit = self.hit(at)?;
        self.windows().into_iter().find(|window| window.id == hit)
    }

    /// The app of the ordinary window at a place, but not that one.
    pub fn app_at(&self, point: Point, but: i32) -> Option<i32> {
        let mut windows = self.windows().into_iter();
        let window = windows.find(|window| window.layer == 0 && window.pid != but && window.area.contains(point));
        window.map(|window| window.pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeDesk;

    #[test]
    fn an_app_is_found_by_what_people_call_it() {
        let desk = FakeDesk::new();
        desk.open_app(10, "Notes", "com.apple.Notes");
        desk.open_app(11, "com.apple.notes", "org.example.impostor");
        desk.open_app(12, "Visual Studio Code", "com.microsoft.VSCode");
        let desk: &dyn Desk = &desk;
        let pid = |name| desk.app(name).map(|app| app.pid);
        assert_eq!(pid("notes"), Some(10));
        assert_eq!(pid("com.apple.Notes"), Some(10), "a bundle id comes before a name");
        assert_eq!(pid("VISUAL STUDIO CODE"), Some(12));
        assert_eq!(pid("Safari"), None);
    }

    #[test]
    fn the_app_at_a_place_has_the_front_window_there() {
        let desk = FakeDesk::new();
        desk.open_window(1, 10, Rect::new(0.0, 0.0, 500.0, 500.0));
        desk.open_window(2, 11, Rect::new(100.0, 100.0, 100.0, 100.0));
        let desk: &dyn Desk = &desk;
        let here = Point::new(150.0, 150.0);
        assert_eq!(desk.app_at(here, 0), Some(11));
        assert_eq!(desk.app_at(here, 11), Some(10));
        assert_eq!(desk.app_at(Point::new(900.0, 900.0), 0), None);
        assert_eq!(desk.display_at(here).unwrap().id, 1);
        assert_eq!(desk.display_at(Point::new(-1.0, 0.0)), None);
    }
}
