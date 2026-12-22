//! What there is at a place of an app, and what a click on it means.

use freefall_system::{Attribute, Facts, Handle, Point, Rect};

use crate::order::Refusal;

/// The most elements to look at: a web page has tens of thousands.
const MOST: usize = 3000;

/// Some apps answer with one of these when their window is on another Space.
const CONTAINERS: [&str; 6] = [
    "AXApplication",
    "AXWindow",
    "AXGroup",
    "AXScrollArea",
    "AXSplitGroup",
    "AXLayoutArea",
];

/// How far up from the element at a place the one that takes the click is: an
/// icon in a button, a text in a link.
const PARENTS: usize = 4;

/// The app is asked first. When it does not know, or knows only a container,
/// the smallest element there.
pub fn element_at(app: &Handle, place: Point) -> Option<Handle> {
    let answer = app.at(place).and_then(|element| {
        let facts = element.facts()?;
        // An app that is not in front can answer with its menu bar.
        let is_there = facts.role == "AXApplication" || facts.area.is_some_and(|area| area.contains(place));
        is_there.then_some((element, facts.role))
    });
    let mut left = match answer {
        Some((element, role)) if !CONTAINERS.contains(&&*role) => return Some(element),
        Some((element, role)) if role != "AXApplication" => vec![element],
        _ => app.windows(),
    };
    let mut best: Option<(Handle, f64)> = None;
    for _ in 0..MOST {
        let Some(element) = left.pop() else { break };
        let Some((area, children)) = area_and_children(&element).filter(|(area, _)| area.contains(place)) else {
            continue;
        };
        if best.as_ref().is_none_or(|(_, surface)| area.surface() <= *surface) {
            best = Some((element, area.surface()));
        }
        left.extend(children);
    }
    best.map(|(element, _)| element)
}

fn area_and_children(element: &Handle) -> Option<(Rect, Vec<Handle>)> {
    let read = element.read(&["AXPosition", "AXSize", "AXChildren"]);
    let read: [_; 3] = read.try_into().ok()?;
    let [Some(Attribute::Point(at)), Some(Attribute::Size(w, h)), children] = read else {
        return None;
    };
    let children = children.and_then(Attribute::elements).unwrap_or_default();
    Some((Rect::new(at.x, at.y, w, h), children))
}

/// What the element is now, if it is still what the agent saw there.
pub fn unchanged(element: &Handle, as_it_was: &Facts) -> Result<Facts, Refusal> {
    let same_name = |now: &Facts| {
        let names = |facts: &Facts| {
            let Facts { role, title, label, .. } = facts.clone();
            (role, title, label, facts.placeholder.clone(), facts.id.clone())
        };
        names(now) == names(as_it_was)
    };
    let same_area = |now: &Facts| {
        now.area
            .zip(as_it_was.area)
            .is_some_and(|(now, then)| is_near(now, then))
    };
    let now = element.facts().filter(|now| same_name(now) && same_area(now));
    now.ok_or_else(|| Refusal::new("stale_target"))
}

/// Rounding alone moves it by less.
fn is_near(one: Rect, other: Rect) -> bool {
    let differences = [one.x - other.x, one.y - other.y, one.w - other.w, one.h - other.h];
    differences.iter().all(|difference| difference.abs() <= 1.0)
}

pub enum Target {
    /// It gets the focus.
    Field(Handle),
    /// It is pressed.
    Control(Handle),
}

/// What a plain click on the element is for. `None`: only its app knows.
pub fn target_of(element: Handle) -> Option<Target> {
    let mut next = Some(element);
    for _ in 0..PARENTS {
        let element = next?;
        let facts = element.facts()?;
        if facts.takes_text() {
            return Some(Target::Field(element));
        }
        if facts.is_control() && element.can("AXPress") {
            return Some(Target::Control(element));
        }
        next = element.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_system::testing::FakeElement;

    use super::*;

    const HERE: Point = Point::new(15.0, 15.0);

    fn placed(role: &str, title: &str, size: f64) -> Arc<FakeElement> {
        FakeElement::new(role)
            .titled(title)
            .placed(Rect::new(10.0, 10.0, size, size))
    }

    fn title(element: Option<Handle>) -> Option<String> {
        element?.text("AXTitle")
    }

    #[test]
    fn the_answer_of_the_app_is_the_element_unless_it_is_a_container() {
        let button = placed("AXButton", "OK", 10.0);
        let app: Handle = placed("AXApplication", "app", 500.0).around(&[button]);
        assert_eq!(title(element_at(&app, HERE)).as_deref(), Some("OK"));
    }

    #[test]
    fn an_app_that_does_not_know_is_searched_window_by_window() {
        let button = placed("AXButton", "OK", 10.0);
        let group = placed("AXGroup", "group", 50.0).around(&[placed("AXImage", "far", 2.0), button]);
        let window = placed("AXWindow", "window", 200.0).around(&[group]);
        // Of no size, so it answers nothing about any place.
        let app = FakeElement::new("AXApplication").with("AXWindows", Attribute::Elements(vec![window]));
        let app: Handle = app;
        assert_eq!(
            title(element_at(&app, HERE)).as_deref(),
            Some("OK"),
            "the smallest there"
        );
        assert_eq!(
            title(element_at(&app, Point::new(100.0, 100.0))).as_deref(),
            Some("window")
        );
        assert!(element_at(&app, Point::new(900.0, 900.0)).is_none());
    }

    #[test]
    fn an_element_that_changed_is_another_one() {
        let button = placed("AXButton", "Send", 10.0);
        let handle: Handle = button.clone();
        let as_it_was = handle.facts().unwrap();
        assert!(unchanged(&handle, &as_it_was).is_ok());
        let is_stale = || unchanged(&handle, &as_it_was).is_err_and(|refused| refused.error == "stale_target");
        let _ = button.clone().placed(Rect::new(10.9, 10.0, 10.0, 9.1));
        assert!(!is_stale(), "less than a point");
        let _ = button.clone().placed(Rect::new(10.0, 12.0, 10.0, 10.0));
        assert!(is_stale());
        let _ = button
            .clone()
            .placed(Rect::new(10.0, 10.0, 10.0, 10.0))
            .titled("Delete");
        assert!(is_stale());
        let _ = button.clone().titled("Send");
        assert!(!is_stale());
        button.forget();
        assert!(is_stale(), "it is gone");
    }

    #[test]
    fn a_click_is_for_the_nearest_thing_that_takes_it() {
        let icon = FakeElement::new("AXImage");
        let button = FakeElement::new("AXButton").titled("Send").doing(&["AXPress"]);
        let button = button.around(&[FakeElement::new("AXGroup").around(std::slice::from_ref(&icon))]);
        assert!(
            matches!(target_of(icon), Some(Target::Control(control)) if control.text("AXTitle").unwrap() == "Send")
        );
        drop(button);
        let words = FakeElement::new("AXStaticText");
        let field = FakeElement::new("AXTextArea").around(std::slice::from_ref(&words));
        assert!(matches!(target_of(words), Some(Target::Field(_))));
        drop(field);
        assert!(
            target_of(FakeElement::new("AXButton")).is_none(),
            "one that says it cannot be pressed"
        );
    }

    #[test]
    fn what_is_far_above_does_not_take_the_click() {
        let deep = FakeElement::new("AXImage");
        let mut kept = vec![deep.clone()];
        for _ in 0..3 {
            let parent = FakeElement::new("AXGroup").around(&kept[kept.len() - 1..]);
            kept.push(parent);
        }
        let button = FakeElement::new("AXButton").doing(&["AXPress"]).around(&kept[3..]);
        assert!(target_of(deep).is_none());
        assert!(target_of(kept[1].clone()).is_some());
        drop(button);
    }
}
