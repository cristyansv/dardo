//! What there is at a place of an app.

use crate::element::{Attribute, Element, Handle};
use crate::place::{Point, Rect};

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

impl dyn Element {
    /// Of an app: what is on top at that place. The app is asked first. When
    /// it does not know, or knows only a container, the smallest element
    /// there.
    pub fn under(&self, place: Point) -> Option<Handle> {
        let answer = self.at(place).and_then(|element| {
            let facts = element.facts()?;
            // An app that is not in front can answer with its menu bar.
            let is_there = facts.role == "AXApplication" || facts.area.is_some_and(|area| area.contains(place));
            is_there.then_some((element, facts.role))
        });
        let mut left = match answer {
            Some((element, role)) if !CONTAINERS.contains(&&*role) => return Some(element),
            Some((element, role)) if role != "AXApplication" => vec![element],
            _ => self.windows(),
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::testing::FakeElement;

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
        assert_eq!(title(app.under(HERE)).as_deref(), Some("OK"));
    }

    #[test]
    fn an_app_that_does_not_know_is_searched_window_by_window() {
        let button = placed("AXButton", "OK", 10.0);
        let group = placed("AXGroup", "group", 50.0).around(&[placed("AXImage", "far", 2.0), button]);
        let window = placed("AXWindow", "window", 200.0).around(&[group]);
        // Of no size, so it answers nothing about any place.
        let app = FakeElement::new("AXApplication").with("AXWindows", Attribute::Elements(vec![window]));
        let app: Handle = app;
        assert_eq!(title(app.under(HERE)).as_deref(), Some("OK"), "the smallest there");
        assert_eq!(title(app.under(Point::new(100.0, 100.0))).as_deref(), Some("window"));
        assert!(app.under(Point::new(900.0, 900.0)).is_none());
    }
}
