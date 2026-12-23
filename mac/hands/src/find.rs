//! What a click on an element means, and whether it is still the same one.

use freefall_protocol::NotDone;
use freefall_system::{Facts, Handle, Rect};

use crate::order::Refusal;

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
    now.ok_or_else(|| Refusal::new(NotDone::StaleTarget))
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

/// What a plain click on the element is for. `None`: only its app knows, or
/// what it is for cannot be asked, and nothing else is.
pub fn target_of(element: Handle) -> Option<Target> {
    let (element, facts) = element.clicked()?;
    if facts.takes_text() || facts.is_secret() {
        Some(Target::Field(element))
    } else {
        element.can("AXPress").then_some(Target::Control(element))
    }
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

    /// The brain has judged the nearest, whether or not it can be pressed.
    #[test]
    fn nothing_but_what_was_judged_is_pressed() {
        let around = |inside: &Arc<FakeElement>| {
            let delete = FakeElement::new("AXButton").titled("Delete").doing(&["AXPress"]);
            delete.around(std::slice::from_ref(inside))
        };
        let icon = FakeElement::new("AXImage");
        let more = FakeElement::new("AXButton").around(std::slice::from_ref(&icon));
        let delete = around(&more);
        assert!(target_of(icon).is_none(), "the app knows what a click on it does");
        drop(delete);
        let password = FakeElement::new("AXSecureTextField");
        let delete = around(&password);
        assert!(matches!(target_of(password), Some(Target::Field(_))));
        drop(delete);
    }
}
