//! What is picked in a menu happens when the menu has closed, a third of a
//! second later. A line that comes sooner finds the app as it was: a form is
//! saved with what was chosen before.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use freefall_lines::Deed;
use freefall_protocol::Mode;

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
            Order::Act(Action::Click { at, .. }) => self.desk.clicked(*at).filter(|window| window.layer == LAYER)?.pid,
            Order::Act(Action::Press(keys)) if matches!(keys[..], ["return" | "space"]) => self.desk.front()?.pid,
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

    fn menus(&self, pid: i32) -> BTreeSet<u32> {
        let windows = self.desk.windows().into_iter();
        let menus = windows.filter(|window| window.pid == pid && window.layer == LAYER);
        menus.map(|window| window.id).collect()
    }
}
