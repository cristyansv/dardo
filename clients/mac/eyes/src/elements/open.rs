//! What is open over an app: its menus, popovers, sheets and dialogs. Found
//! without walking the app, so that no limit cuts them.

use freefall_system::{Attribute, Facts, Handle};

use super::context::layer_of;

/// How far up from the element with the keys what opened is looked for.
const PARENTS: usize = 16;

pub(super) fn open_containers(app: &Handle, windows: &[Handle]) -> Vec<Handle> {
    let mut open: Vec<Handle> = Vec::new();
    let mut add = |element: Handle, facts: &Facts| {
        // A menu that is closed is there too, and nowhere.
        let shows = facts.area.is_some_and(|area| area.w > 1.0 && area.h > 1.0);
        if layer_of(facts).is_some() && shows && !open.iter().any(|known| known.is(&*element)) {
            open.push(element);
        }
    };
    // Menus of a right click and of a pop-up button.
    for child in app.children() {
        if let Some(facts) = child.facts() {
            add(child, &facts);
        }
    }
    for window in windows {
        let Some((facts, children)) = window.facts_and("AXChildren") else {
            continue;
        };
        add(window.clone(), &facts);
        for child in children.and_then(Attribute::elements).unwrap_or_default() {
            if let Some(facts) = child.facts() {
                add(child, &facts);
            }
        }
    }
    for child in open_in_menu_bar(app) {
        if let Some(facts) = child.facts() {
            add(child, &facts);
        }
    }
    // The keys go to what just opened, wherever it is.
    let mut next = app.focused();
    for _ in 0..PARENTS {
        let Some(element) = next else { break };
        let Some((facts, parent)) = element.facts_and("AXParent") else {
            break;
        };
        if layer_of(&facts).is_some() {
            add(element, &facts);
            break;
        }
        if matches!(facts.role.as_str(), "AXWindow" | "AXApplication") {
            break;
        }
        next = parent.and_then(Attribute::element);
    }
    open
}

fn open_in_menu_bar(app: &Handle) -> Vec<Handle> {
    let items = app.element("AXMenuBar").map(|bar| bar.children()).unwrap_or_default();
    let menus = |item: Handle| {
        let mut read = item.read(&["AXSelected", "AXChildren"]).into_iter().flatten();
        match (read.next(), read.next()) {
            (Some(Attribute::Flag(true)), Some(Attribute::Elements(menus))) => menus,
            _ => Vec::new(),
        }
    };
    items.into_iter().flat_map(menus).collect()
}
