//! Whether anything over the front app could have taken the keys from it: a
//! password manager's panel or a login window can, without its app coming to
//! the front.

use std::path::{Path, PathBuf};

use freefall_system::{Rect, Window};

/// `kCGMainMenuWindowLevel` and `kCGStatusWindowLevel`.
const MENU_BAR: i64 = 24;
const MENU_BAR_ICONS: i64 = 25;
const SLACK: f64 = 0.5;

/// What the system puts over everything and never takes a key: the name it
/// goes by and its program. Any app can take the name.
const NEVER_TAKE_KEYS: [(&str, &str); 7] = [
    ("Dock", "/System/Library/CoreServices/Dock.app/Contents/MacOS/Dock"),
    (
        "SystemUIServer",
        "/System/Library/CoreServices/SystemUIServer.app/Contents/MacOS/SystemUIServer",
    ),
    (
        "Control Center",
        "/System/Library/CoreServices/ControlCenter.app/Contents/MacOS/ControlCenter",
    ),
    ("Window Server", WINDOW_SERVER),
    ("Window Server", WINDOW_SERVER_LINK),
    ("WindowServer", WINDOW_SERVER),
    ("WindowServer", WINDOW_SERVER_LINK),
];
const WINDOW_SERVER: &str = "/System/Library/PrivateFrameworks/SkyLight.framework/Versions/A/Resources/WindowServer";
const WINDOW_SERVER_LINK: &str = "/System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer";

/// `windows` from the front one back, and `own` the process of Freefall. Not
/// when the app has no window.
pub(crate) fn has_the_keys(front: i32, windows: &[Window], own: i32, program: impl Fn(i32) -> Option<PathBuf>) -> bool {
    let is_system = |window: &Window| {
        let is = |(name, path): &(&str, &str)| {
            window.owner == *name && program(window.pid).as_deref() == Some(Path::new(path))
        };
        NEVER_TAKE_KEYS.iter().any(is)
    };
    let menu_bars = windows
        .iter()
        .filter(|window| window.layer == MENU_BAR && is_system(window));
    let menu_bars: Vec<_> = menu_bars.map(|window| window.area).collect();
    let is_there = |window: &&Window| window.alpha > 0.0 && window.area.w > 1.0 && window.area.h > 1.0;
    let mut others = windows.iter().filter(|window| window.pid != own).filter(is_there);
    others
        .find(|window| window.pid == front || !(is_system(window) || is_menu_bar_icon(window, &menu_bars)))
        .is_some_and(|window| window.pid == front)
}

/// Not its menu, nor a panel that hangs from it.
fn is_menu_bar_icon(window: &Window, menu_bars: &[Rect]) -> bool {
    let within = |bar: &Rect| {
        window.area.h <= bar.h + SLACK
            && (window.area.y - bar.y).abs() <= SLACK
            && window.area.x >= bar.x - SLACK
            && window.area.right() <= bar.right() + SLACK
    };
    window.layer == MENU_BAR_ICONS && menu_bars.iter().any(within)
}

#[cfg(test)]
mod tests {
    use freefall_system::Desk;

    use super::*;

    const APP: i32 = 42;
    const FREEFALL: i32 = 1;

    fn window(pid: i32, owner: &str, layer: i64, area: Rect) -> Window {
        Window {
            id: 1,
            pid,
            owner: owner.into(),
            layer,
            area,
            alpha: 1.0,
        }
    }

    fn of(pid: i32, owner: &str, layer: i64) -> Window {
        window(pid, owner, layer, Rect::new(0.0, 0.0, 300.0, 300.0))
    }

    /// 30 to 33 and 45 are the system's own. The others say they are.
    fn program(pid: i32) -> Option<PathBuf> {
        let path = match pid {
            30 => "/System/Library/PrivateFrameworks/SkyLight.framework/Versions/A/Resources/WindowServer",
            31 => "/System/Library/CoreServices/ControlCenter.app/Contents/MacOS/ControlCenter",
            32 => "/System/Library/CoreServices/SystemUIServer.app/Contents/MacOS/SystemUIServer",
            33 => "/System/Library/CoreServices/Dock.app/Contents/MacOS/Dock",
            40 => "/Applications/Dock.app/Contents/MacOS/Dock",
            43 => "/System/Volumes/Data/System/Library/CoreServices/Dock.app/Contents/MacOS/Dock",
            44 => "/System/Library/CoreServices/Dock.app/Contents/MacOS/Dock2",
            45 => "/System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer",
            _ => return None,
        };
        Some(path.into())
    }

    fn keys(windows: &[Window]) -> bool {
        has_the_keys(APP, windows, FREEFALL, program)
    }

    fn under(above: Window) -> bool {
        keys(&[above, of(APP, "App", 0)])
    }

    #[test]
    fn an_app_has_the_keys_when_its_window_is_the_front_one() {
        assert!(keys(&[of(APP, "App", 0), of(7, "Passwords", 0)]));
        assert!(under(of(FREEFALL, "Freefall", 101)), "what Freefall shows takes none");
        let invisible = Window {
            alpha: 0.0,
            ..of(9, "Ghost", 0)
        };
        assert!(under(invisible.clone()));
        assert!(under(window(8, "Dot", 0, Rect::new(5.0, 5.0, 1.0, 1.0))));
        assert!(!keys(&[]) && !keys(&[of(30, "Window Server", 24)]), "it has no window");
        assert!(!keys(&[Window { pid: APP, ..invisible }]));
    }

    #[test]
    fn anything_else_over_it_may_have_taken_them() {
        for layer in [0, 3, 8, 20, 25, 101, 1000] {
            assert!(!under(of(7, "Passwords", layer)), "layer {layer}");
        }
        assert!(!under(of(7, "loginwindow", 2002)));
    }

    #[test]
    fn what_the_system_puts_there_takes_none_and_only_that() {
        for (pid, name, layer) in [
            (30, "Window Server", 24),
            (45, "WindowServer", 24),
            (31, "Control Center", 25),
            (32, "SystemUIServer", 25),
            (33, "Dock", 20),
        ] {
            assert!(under(of(pid, name, layer)), "{name}");
        }
        for (pid, name) in [
            (40, "Dock"),           // an app that calls itself so
            (41, "Control Center"), // whose program nobody can tell
            (43, "Dock"),           // on the disk everybody can write to
            (44, "Dock"),           // next to the real one
            (33, "Control Center"), // the real Dock under another name
            (33, "Passwords"),
            (33, ""),
        ] {
            assert!(!under(of(pid, name, 20)), "{pid} as {name}");
        }
    }

    #[test]
    fn an_icon_in_the_menu_bar_takes_none_but_what_opens_from_it_may() {
        let bar = |pid, layer, area| window(pid, "Window Server", layer, area);
        let (laptop, right) = (Rect::new(0.0, 0.0, 1512.0, 37.0), Rect::new(1512.0, 0.0, 1920.0, 24.0));
        let under = |bars: [Window; 2], icon: Window| {
            let mut windows = vec![icon, of(APP, "App", 0)];
            windows.extend(bars);
            keys(&windows)
        };
        let bars = || [bar(30, 24, laptop), bar(30, 24, right)];
        let icon = |layer, x, y, w, h| window(7, "Dropbox", layer, Rect::new(x, y, w, h));
        assert!(under(bars(), icon(25, 1200.0, 0.0, 30.0, 37.0)));
        assert!(under(bars(), icon(25, 1600.0, 0.0, 28.0, 24.0)), "on the second screen");
        for (what, icon) in [
            ("a panel under the bar", icon(25, 1100.0, 37.0, 360.0, 420.0)),
            ("one that starts in it", icon(25, 1100.0, 0.0, 360.0, 420.0)),
            (
                "taller than the bar of its own screen",
                icon(25, 1600.0, 0.0, 28.0, 37.0),
            ),
            ("a menu", icon(101, 1200.0, 0.0, 30.0, 37.0)),
            ("no icon", icon(24, 1200.0, 0.0, 30.0, 37.0)),
        ] {
            assert!(!under(bars(), icon), "{what}");
        }
        let icon = || icon(25, 1200.0, 0.0, 30.0, 37.0);
        let hidden = [bar(30, 0, laptop), bar(30, 25, laptop)];
        assert!(!under(hidden, icon()), "no menu bar shows");
        let drawn = [bar(41, 24, laptop), bar(41, 24, right)];
        assert!(!under(drawn, icon()), "something that looks like one");
    }

    #[test]
    #[ignore = "reads where this Mac's menu bars are: it needs a screen that is on and unlocked"]
    fn the_window_list_tells_where_the_menu_bars_are() {
        let desk = freefall_system::Mac;
        let is_bar = |window: &Window| window.layer == MENU_BAR && window.owner == "Window Server";
        let bars: Vec<_> = desk.windows().into_iter().filter(is_bar).collect();
        for display in desk.displays() {
            let at_its_top = |bar: &Window| {
                (bar.area.x, bar.area.y, bar.area.w) == {
                    let Rect { x, y, w, .. } = display.area;
                    (x, y, w)
                }
            };
            assert!(bars.iter().any(at_its_top));
        }
    }
}
