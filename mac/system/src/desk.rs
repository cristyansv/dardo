//! What is on the Mac's desk now: its screens, the pointer, the windows and
//! the apps they belong to.

use std::path::PathBuf;

use crate::element::{Answer, Handle};
use crate::place::{Display, Point, Rect};
use crate::process::Process;

/// `kCGMainMenuWindowLevel` and `kCGStatusWindowLevel`.
pub(crate) const MENU_BAR: i64 = 24;
const ICON: i64 = 25;
pub(crate) const WINDOW_SERVER: &str = "Window Server";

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
    /// Whose part of the menu bar is at that place. Its icons can share one
    /// window, and only accessibility tells them apart.
    fn in_menu_bar(&self, at: Point) -> Option<i32>;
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
    /// The same of an app that is only one of many to ask: when it hangs,
    /// nobody waits for it.
    fn glance(&self, pid: i32) -> Handle {
        self.elements(pid)
    }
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

impl Window {
    /// The menu bar of a screen, which belongs to no app.
    pub fn is_menu_bar(&self) -> bool {
        (self.layer, &*self.owner) == (MENU_BAR, WINDOW_SERVER)
    }

    /// One of the icons on its right side, where macOS gives each a window.
    pub fn is_icon(&self) -> bool {
        self.layer == ICON
    }

    /// One that somebody sees and can work in. Many apps keep others of a
    /// single point.
    pub fn is_ordinary(&self) -> bool {
        self.layer == 0 && self.alpha > 0.0 && self.area.w > 1.0 && self.area.h > 1.0
    }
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

    /// The front one of that app at a place, whatever covers it.
    pub fn window_of(&self, app: i32, at: Point) -> Option<Window> {
        let mut windows = self.windows().into_iter();
        windows.find(|window| window.pid == app && window.area.contains(at))
    }

    /// The app that takes a click at a place, but not that one: then it is
    /// the app of the ordinary window there.
    pub fn app_at(&self, point: Point, but: i32) -> Option<i32> {
        let is_other = |window: &Window| window.pid != but;
        let ordinary = || {
            let is_there = |window: &Window| window.layer == 0 && window.area.contains(point);
            self.windows()
                .into_iter()
                .find(|window| is_other(window) && is_there(window))
        };
        let window = self.clicked(point).filter(is_other).or_else(ordinary)?;
        match window.is_menu_bar() || window.is_icon() {
            true => self.in_menu_bar(point).filter(|app| *app != but),
            false => Some(window.pid),
        }
    }

    /// The app that would be in front without that one: its window is the
    /// first of all others. What belongs to no app is not asked for.
    pub fn app_under(&self, top: i32) -> Option<App> {
        let apps = self.apps();
        let is_other = |window: &Window| window.pid != top && window.is_ordinary();
        let mut others = self.windows().into_iter().filter(is_other);
        others.find_map(|window| apps.iter().find(|app| app.pid == window.pid).cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::Attribute;
    use crate::testing::{FakeDesk, FakeElement};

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
        assert_eq!(desk.window_of(10, here).map(|window| window.id), Some(1));
        assert_eq!(desk.app_at(Point::new(900.0, 900.0), 0), None);
        assert_eq!(desk.display_at(here).unwrap().id, 1);
        assert_eq!(desk.display_at(Point::new(-1.0, 0.0)), None);
    }

    #[test]
    fn what_floats_over_the_windows_takes_the_clicks_that_do_not_go_through_it() {
        let desk = FakeDesk::new();
        let area = Rect::new(0.0, 0.0, 500.0, 500.0);
        desk.open_window(1, 10, area);
        desk.float_window(2, 20, area);
        let here = Point::new(150.0, 150.0);
        let app_at = |but| (&desk as &dyn Desk).app_at(here, but);
        assert_eq!(app_at(0), Some(20), "a panel");
        assert_eq!(app_at(20), Some(10));
        desk.let_through(2);
        assert_eq!(app_at(0), Some(10), "it only draws over the screen");
    }

    #[test]
    fn under_an_app_is_the_one_whose_window_comes_next() {
        const TOP: i32 = 10;
        let area = Rect::new(0.0, 0.0, 500.0, 500.0);
        let desk = FakeDesk::new();
        let under = || (&desk as &dyn Desk).app_under(TOP).map(|app| app.name);
        for (pid, name) in [(11, "Chat"), (12, "Notes"), (13, "Helper"), (TOP, "Settings")] {
            desk.open_app(pid, name, "org.example.app");
        }
        desk.open_window(1, TOP, area);
        assert_eq!(under(), None);
        desk.open_window(2, 11, area);
        desk.open_window(3, 12, area);
        desk.open_window(4, 13, Rect::new(0.0, 0.0, 1.0, 1.0));
        desk.open_window(5, 99, area);
        desk.float_window(6, 13, area);
        desk.open_window(7, TOP, area);
        assert_eq!(
            under().as_deref(),
            Some("Notes"),
            "nobody sees or knows the ones before"
        );
        desk.send_back(12);
        assert_eq!(under().as_deref(), Some("Chat"));
    }

    #[test]
    fn the_icons_in_the_menu_bar_share_its_window_and_each_belongs_to_an_app() {
        const FRONT: i32 = 10;
        const CLOCK: i32 = 20;
        let desk = FakeDesk::new();
        desk.show_menu_bar(1, Rect::new(0.0, 0.0, 1440.0, 24.0));
        let bar = |name, x| {
            let item = FakeElement::new("AXMenuBarItem").placed(Rect::new(x, 0.0, 40.0, 24.0));
            let bar = FakeElement::new("AXMenuBar").around(&[item]);
            FakeElement::new("AXApplication").with(name, Attribute::Element(bar))
        };
        desk.describe(FRONT, bar("AXMenuBar", 50.0).of(FRONT));
        desk.describe(CLOCK, bar("AXExtrasMenuBar", 1400.0).of(CLOCK));
        let app_at = |x, but| (&desk as &dyn Desk).app_at(Point::new(x, 12.0), but);
        assert_eq!(app_at(1410.0, 0), Some(CLOCK));
        assert_eq!(app_at(60.0, 0), Some(FRONT));
        assert_eq!(app_at(700.0, 0), None, "nothing is there");
        assert_eq!(app_at(1410.0, CLOCK), None);
    }
}
