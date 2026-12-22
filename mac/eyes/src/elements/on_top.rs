//! What is open over the app in front and belongs to others: the Control
//! Center, the menu of an icon, a notification. The window server knows which
//! windows lie over it, so only their apps are asked.

use freefall_system::{Desk, Facts, Handle, Mapping, Rect, Window};

use super::context::{dialog_around, is_panel};
use super::walk::{Around, shows};

/// The level of the Dock itself, whose window covers the screen for as long as
/// it shows.
const DOCK: i64 = 20;
/// Some apps keep a window that nobody can see.
const VISIBLE: f64 = 0.1;
/// How far up from the middle of a menu the menu is.
const PARENTS: usize = 16;

/// The front one first, each with what is around it. `but`: the app in front,
/// which lists its own, and Freefall.
pub(super) fn on_top(desk: &dyn Desk, windows: &[Window], but: &[i32], picture: Mapping) -> Vec<(Handle, Around)> {
    let over = windows
        .iter()
        .filter(|window| is_over(window, picture.area) && !but.contains(&window.pid));
    over.flat_map(|window| {
        let Some(shown) = contents(&desk.glance(window.pid), window.area) else {
            return vec![];
        };
        let in_panel = is_panel(desk, window.pid);
        let around = Around {
            dialog: dialog_around(&shown, in_panel),
            layer: Some("popover"),
            ..Around::default()
        };
        // The window itself would be taken for a question.
        let parts = if in_panel { shown.children() } else { vec![shown] };
        parts.into_iter().map(|part| (part, around.clone())).collect()
    })
    .collect()
}

fn is_over(window: &Window, picture: Rect) -> bool {
    let is_always_there = window.layer == DOCK || window.is_menu_bar() || window.is_icon();
    let shows = window.alpha > VISIBLE && shows(window.area) && window.area.common(picture).is_some();
    window.layer > 0 && shows && !is_always_there
}

/// What accessibility knows of a window: one of its app's, or, when it is a
/// menu, what there is around its middle.
fn contents(app: &Handle, window: Rect) -> Option<Handle> {
    let is_it = |facts: &Facts| facts.area.is_some_and(|area| is_same(area, window));
    let mut listed = app.elements("AXWindows").into_iter();
    listed
        .find(|listed| listed.facts().is_some_and(|facts| is_it(&facts)))
        .or_else(|| {
            let mut outwards = app.at(window.center())?.outwards().take(PARENTS);
            outwards.find(|(_, facts)| is_it(facts)).map(|(element, _)| element)
        })
}

/// Accessibility can count its edges in or leave them out.
fn is_same(one: Rect, other: Rect) -> bool {
    let common = one.common(other).map_or(0.0, Rect::surface);
    common > 0.8 * one.surface().max(other.surface())
}

#[cfg(test)]
mod tests {
    use freefall_system::Display;

    use super::*;

    const SCREEN: Display = Display {
        id: 1,
        area: Rect::new(0.0, 0.0, 1440.0, 900.0),
        scale: 1.0,
    };

    fn window(layer: i64, area: Rect) -> Window {
        Window {
            id: 1,
            pid: 10,
            owner: "Some app".into(),
            layer,
            area,
            alpha: 1.0,
        }
    }

    #[test]
    fn what_is_always_there_did_not_open() {
        let panel = Rect::new(1000.0, 30.0, 300.0, 400.0);
        let is_over = |window: Window| is_over(&window, SCREEN.area);
        assert!(is_over(window(101, panel)));
        assert!(is_over(window(3, panel)), "a panel that stays on top");
        assert!(!is_over(window(0, panel)));
        assert!(!is_over(window(-2_147_483_601, panel)), "a widget on the desktop");
        assert!(!is_over(window(DOCK, SCREEN.area)));
        assert!(
            !is_over(window(25, Rect::new(1400.0, 0.0, 30.0, 24.0))),
            "an icon in the menu bar"
        );
        let bar = Window {
            owner: "Window Server".into(),
            ..window(24, Rect::new(0.0, 0.0, 1440.0, 24.0))
        };
        assert!(!is_over(bar));
        assert!(is_over(window(24, SCREEN.area)), "only that of an app");
        assert!(
            !is_over(window(101, Rect::new(1440.0, 0.0, 300.0, 300.0))),
            "on another screen"
        );
        assert!(!is_over(window(1000, Rect::new(0.0, 899.0, 1.0, 1.0))));
        let unseen = Window {
            alpha: 0.01,
            ..window(1000, panel)
        };
        assert!(!is_over(unseen));
    }

    #[test]
    fn a_window_is_known_by_where_it_is() {
        let menu = Rect::new(1447.0, 34.0, 219.0, 187.0);
        assert!(is_same(menu, menu));
        assert!(is_same(menu.grown(-5.0), menu), "without its edges");
        assert!(!is_same(Rect::new(188.0, 38.0, 180.0, 180.0), SCREEN.area));
        assert!(!is_same(menu, Rect::new(1700.0, 34.0, 219.0, 187.0)));
    }
}
