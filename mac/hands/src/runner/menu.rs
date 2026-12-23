//! What is picked in a menu happens when the menu has closed, a third of a
//! second later. A line that comes sooner finds the app as it was: a form is
//! saved with what was chosen before.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use freefall_lines::Deed;
use freefall_protocol::Mode;
use freefall_system::{Handle, Point, Process};

use super::Runner;
use super::send::LOOK;
use crate::brake::Ticket;
use crate::order::{Action, Order, Scope};

/// Where the Mac puts menus, over all other windows.
const LAYER: i64 = 101;

/// For a menu that does not close: what was picked is dim, or only a title.
const PATIENCE: Duration = Duration::from_secs(1);

/// The menus an app has open.
pub(super) struct Menu {
    pid: i32,
    open: BTreeSet<u32>,
}

impl Runner {
    /// The menu that the order picks something in, if it does.
    pub(super) fn menu_of(&self, order: &Order, scope: &Scope) -> Option<Menu> {
        if !matches!(scope.mode, Mode::Background | Mode::Drive) {
            return None;
        }
        let pid = match order {
            Order::Use(it) if it.deed == Deed::Press && it.as_it_was.role == "AXMenuItem" => it.element.pid(),
            Order::Act(Action::Click { at, .. }) => {
                let window = self.desk.clicked(*at).filter(|window| window.layer == LAYER)?;
                Some(window.pid).filter(|pid| !self.is_panel(*pid, *at))?
            }
            Order::Act(Action::Press(keys)) if matches!(keys[..], ["return" | "space"]) => match scope.mode {
                Mode::Background => self.app_behind(scope.app.as_ref(), None).ok()?.pid,
                _ => self.desk.front()?.pid,
            },
            _ => return None,
        };
        let open = self.menus(pid);
        (!open.is_empty()).then_some(Menu { pid, open })
    }

    /// Waits until it has, or until another one opens beside it.
    pub(super) fn has_closed(&self, menu: &Menu, ticket: &Ticket) -> bool {
        let until = Instant::now() + PATIENCE;
        while self.menus(menu.pid) == menu.open {
            if Instant::now() >= until || !ticket.rest(LOOK) {
                return false;
            }
        }
        true
    }

    /// The menu that an app has open, and the element that all of it is in. What
    /// else lies on that layer is none, such as a help tag.
    pub(super) fn open_menu(&self, app: Process) -> Option<(Menu, Handle)> {
        let elements = self.desk.elements(app.pid);
        let windows = self.desk.windows().into_iter();
        let mut windows = windows.filter(|window| window.pid == app.pid && window.layer == LAYER);
        let element = windows.find_map(|window| {
            let around = elements.at(window.area.center())?.outwards();
            Some(around.filter(|(_, facts)| facts.role == "AXMenu").last()?.0)
        })?;
        let open = self.menus(app.pid);
        Some((Menu { pid: app.pid, open }, element))
    }

    pub(super) fn is_away(&self, menu: &Menu) -> bool {
        self.menus(menu.pid).is_disjoint(&menu.open)
    }

    /// The Control Center is on that layer too, and stays open. An app that
    /// does not know what is there answers with itself.
    fn is_panel(&self, pid: i32, at: Point) -> bool {
        let there = self.desk.elements(pid).at(at).into_iter();
        let roles = there
            .flat_map(|element| element.outwards())
            .map(|(_, facts)| facts.role);
        let around: Vec<_> = roles.take_while(|role| role != "AXApplication").collect();
        !around.is_empty() && around.iter().all(|role| role != "AXMenu")
    }

    fn menus(&self, pid: i32) -> BTreeSet<u32> {
        let windows = self.desk.windows().into_iter();
        let menus = windows.filter(|window| window.pid == pid && window.layer == LAYER);
        menus.map(|window| window.id).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_lines::Button;
    use freefall_system::testing::{FakeDesk, FakeElement};
    use freefall_system::{OwnWindows, Point, Rect};

    use super::*;
    use crate::testing::{FakeFrames, FakePoster, FakeWorkspace};

    const CENTER: i32 = 20;
    const AREA: Rect = Rect::new(100.0, 100.0, 200.0, 200.0);

    /// Whether a click waits for a menu when this is all that is open there.
    fn waits(open: &Arc<FakeElement>) -> bool {
        let desk = Arc::new(FakeDesk::new());
        desk.open_app(CENTER, "Control Center", "org.example.center");
        desk.float_window(1, CENTER, AREA);
        let app = FakeElement::new("AXApplication").of(CENTER).placed(AREA);
        desk.describe(CENTER, app.around(std::slice::from_ref(open)));
        let runner = Runner::new(
            desk,
            OwnWindows::default(),
            Box::new(FakePoster::default()),
            Box::new(FakeWorkspace::default()),
            Box::new(FakeFrames::default()),
        );
        let click = Action::Click {
            at: Point::new(150.0, 150.0),
            button: Button::Left,
            count: 1,
        };
        let scope = Scope {
            mode: Mode::Drive,
            app: None,
            sees_itself: false,
        };
        runner.menu_of(&Order::Act(click), &scope).is_some()
    }

    fn open(role: &str, inside: &str) -> Arc<FakeElement> {
        let inside = FakeElement::new(inside).placed(AREA);
        FakeElement::new(role).placed(AREA).around(&[inside])
    }

    #[test]
    fn a_panel_on_the_layer_of_the_menus_stays_so_nobody_waits_for_it() {
        assert!(waits(&open("AXMenu", "AXMenuItem")));
        assert!(
            waits(&open("AXMenu", "AXButton")),
            "in an item that shows more than words"
        );
        assert!(!waits(&open("AXWindow", "AXCheckBox")));
        assert!(
            waits(&FakeElement::new("AXWindow")),
            "the app does not know what is there"
        );
    }
}
