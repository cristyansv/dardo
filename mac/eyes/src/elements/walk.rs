//! A walk through the windows of an app for what can be used or read in a
//! picture.

use std::rc::Rc;

use freefall_protocol::brain::AxElement;
use freefall_system::{Attribute, Facts, Handle, Mapping, Point, Rect};

use super::Row;
use super::context::{NAME, cut, dialog_around, dialog_text, is_dialog, layer_of, own_name};
use super::open::open_containers;
use crate::budget::Budget;

/// What an element has from what it is in.
#[derive(Clone, Default)]
pub(super) struct Around {
    /// The nearest container with a name, for an element without one.
    pub ancestor: String,
    pub dialog: String,
    pub layer: Option<&'static str>,
}

struct Step {
    element: Handle,
    around: Rc<Around>,
    /// It opened over the app, and this is its own turn.
    is_open: bool,
}

/// At most so many of the elements of an app in the picture, and whether there
/// may be more.
pub(super) fn walk(app: &Handle, picture: Mapping, most: usize, budget: Budget) -> (Vec<Row>, bool) {
    let windows = app.windows();
    let open = open_containers(app, &windows).into_iter().map(|open| {
        let around = Around {
            dialog: dialog_around(&open, false),
            ..Around::default()
        };
        (open, around)
    });
    walk_through(open.collect(), windows, picture, most, budget)
}

/// The same of what is open, each with what is around it, and then of windows,
/// the front one first.
pub(super) fn walk_through(
    open: Vec<(Handle, Around)>,
    windows: Vec<Handle>,
    picture: Mapping,
    most: usize,
    mut budget: Budget,
) -> (Vec<Row>, bool) {
    let nothing = Rc::new(Around::default());
    let windows = windows.into_iter().map(|window| Step {
        element: window,
        around: nothing.clone(),
        is_open: false,
    });
    let opened = open.iter().map(|(open, around)| Step {
        element: open.clone(),
        around: Rc::new(around.clone()),
        is_open: true,
    });
    // The last one is next.
    let mut left: Vec<Step> = opened.chain(windows).collect();
    left.reverse();
    let mut rows = Vec::new();
    while let Some(Step {
        element,
        around,
        is_open,
    }) = left.pop()
    {
        if rows.len() == most || !budget.take() {
            return (rows, true);
        }
        if !is_open && open.iter().any(|(open, _)| open.is(&*element)) {
            continue;
        }
        let Some((facts, children)) = element.facts_and("AXChildren") else {
            continue;
        };
        // In an open menu there is each one it could open, and it is nowhere.
        let is_closed = facts.role == "AXMenu" && around.layer == Some("menu") && !facts.area.is_some_and(shows);
        if facts.is_secret() || is_closed {
            continue;
        }
        let around = match layer_of(&facts) {
            Some(layer) if around.layer != Some(layer) => Rc::new(Around {
                layer: Some(layer),
                ..(*around).clone()
            }),
            _ => around,
        };
        let children = children.and_then(Attribute::elements).unwrap_or_default();
        if !children.is_empty() && !facts.takes_text() {
            let inside = inside(&element, &facts, &around);
            let children = shown(&element, &facts).unwrap_or(children);
            left.extend(children.into_iter().rev().map(|element| Step {
                element,
                around: inside.clone(),
                is_open: false,
            }));
        }
        let written = || Some(element.value().unwrap_or_default());
        if let Some(info) = describe(&facts, written, &around, picture) {
            rows.push(Row { info, element, facts });
        }
    }
    (rows, false)
}

/// Of a list its header and the rows that show: a thousand notes take longer
/// than anybody waits. `None`: it does not say, or is no list.
fn shown(list: &Handle, facts: &Facts) -> Option<Vec<Handle>> {
    if !matches!(facts.role.as_str(), "AXTable" | "AXOutline") {
        return None;
    }
    let mut read = list.read(&["AXHeader", "AXVisibleRows"]).into_iter();
    let header = read.next()?.and_then(Attribute::element);
    let rows = read.next()??.elements().filter(|rows| !rows.is_empty())?;
    Some(header.into_iter().chain(rows).collect())
}

fn inside(container: &Handle, facts: &Facts, around: &Rc<Around>) -> Rc<Around> {
    let ancestor = match (facts.role.as_str(), own_name(facts)) {
        // The title of a document says nothing of the buttons around it.
        ("AXWindow", _) => "",
        (_, "") => &around.ancestor,
        (_, name) => cut(name, NAME),
    };
    let dialog = is_dialog(facts).then(|| dialog_text(container, facts));
    if dialog.is_none() && ancestor == around.ancestor {
        return around.clone();
    }
    Rc::new(Around {
        ancestor: ancestor.to_string(),
        dialog: dialog.unwrap_or_else(|| around.dialog.clone()),
        layer: around.layer,
    })
}

/// `written`: what is written in it, unless that is nobody's business. `None`:
/// nothing to use or to read, or not in the picture.
pub(super) fn describe(
    facts: &Facts,
    written: impl FnOnce() -> Option<String>,
    around: &Around,
    picture: Mapping,
) -> Option<AxElement> {
    let is_field = facts.takes_text() || facts.is_secret();
    let is_listed = is_field
        || facts.is_control()
        || matches!(facts.role.as_str(), "AXStaticText" | "AXCell" | "AXRow" | "AXImage");
    let [x, y, w, h] = place(facts.area.filter(|_| is_listed)?, picture)?;
    let written = written();
    let value = written.as_deref().unwrap_or_default();
    // Of a field that nobody read, its kind says enough.
    let is_known = !value.is_empty() || is_field && written.is_none();
    let is_named = [&facts.title, &facts.label, &facts.placeholder, &facts.id]
        .iter()
        .any(|name| !name.is_empty());
    let ancestor = match is_named || !facts.help.is_empty() {
        true => "",
        false => &around.ancestor,
    };
    // A control without a name is still one to click on when something says
    // what it is.
    let has_a_hint = facts.is_control() && !(facts.help.is_empty() && ancestor.is_empty());
    let some = |text: &str| (!text.is_empty()).then(|| text.to_string());
    (is_named || is_known || has_a_hint).then(|| AxElement {
        role: reported_role(facts).to_string(),
        title: some(&facts.title),
        label: some(&facts.label),
        placeholder: some(&facts.placeholder),
        id: some(&facts.id),
        value: some(cut(value, NAME)),
        help: some(cut(&facts.help, NAME)),
        ancestor: some(ancestor),
        dialog: some(&around.dialog),
        layer: around.layer.map(str::to_string),
        enabled: (!facts.enabled).then_some(false),
        x,
        y,
        w,
        h,
        ..AxElement::default()
    })
}

/// In pixels of the picture, cut off where it ends. Not of what starts
/// outside of it, or does not show.
pub(super) fn place(area: Rect, picture: Mapping) -> Option<[i64; 4]> {
    if !shows(area) {
        return None;
    }
    let (x, y) = picture.in_picture(Point::new(area.x, area.y))?;
    let end = Point::new(
        area.right().min(picture.area.right() - 0.5),
        area.bottom().min(picture.area.bottom() - 0.5),
    );
    let (right, bottom) = picture.in_picture(end)?;
    Some([x, y, (right - x).max(1), (bottom - y).max(1)])
}

/// Less is nothing to see.
pub(super) fn shows(area: Rect) -> bool {
    area.w > 1.0 && area.h > 1.0
}

/// A search field says so in its subrole. The brain lets Return in one go
/// without asking, and never because of a label.
pub(super) fn reported_role(facts: &Facts) -> &str {
    match (facts.role.as_str(), facts.subrole.as_str()) {
        _ if facts.is_secret() => "AXSecureTextField",
        ("AXTextField", "AXSearchField") => "AXSearchField",
        (role, _) => role,
    }
}
