//! What a click on an element means, and whether it is still the same one.

use freefall_system::{Facts, Handle, Rect};

use crate::order::Refusal;

/// How far up from the element at a place the one that takes the click is: an
/// icon in a button, a text in a link.
const PARENTS: usize = 4;

/// What the element is now, if it is still what the agent saw there.
pub fn unchanged(element: &Handle, as_it_was: &Facts) -> Result<Facts, Refusal> {
    let same_name = |now: &Facts| {
        let names = |facts: &Facts| {
            let facts = facts.clone();
            [
                facts.role,
                facts.subrole,
                facts.title,
                facts.label,
                facts.placeholder,
                facts.id,
            ]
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
    element.outwards().take(PARENTS).find_map(|(element, facts)| {
        if facts.takes_text() {
            Some(Target::Field(element))
        } else if facts.is_control() && element.can("AXPress") {
            Some(Target::Control(element))
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_system::Attribute;
    use freefall_system::testing::FakeElement;

    use super::*;

    fn placed(role: &str, title: &str, size: f64) -> Arc<FakeElement> {
        FakeElement::new(role)
            .titled(title)
            .placed(Rect::new(10.0, 10.0, size, size))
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
        let _ = button
            .clone()
            .with("AXSubrole", Attribute::Text("AXCloseButton".into()));
        assert!(is_stale(), "it is for something else");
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
