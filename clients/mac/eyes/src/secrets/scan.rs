//! Every password field in the windows of an app, also those without the
//! keys. As many as can be found: an app that hides one hides it from here.

use freefall_system::{Handle, Rect};

use super::ask::{WEB_AREA, area, ask, elements, kind};
use crate::budget::Budget;

pub(super) const ELEMENTS: usize = 1500;

pub(super) fn scan(app: &Handle, mut budget: Budget) -> Vec<Rect> {
    let mut fields = Vec::new();
    let mut left = vec![app.windows()];
    while let Some(siblings) = left.pop() {
        let (mut pages, mut others) = (Vec::new(), Vec::new());
        for element in siblings {
            if !budget.take() {
                return fields;
            }
            let names = ["AXRole", "AXSubrole", "AXPosition", "AXSize", "AXChildren"];
            let [role, subrole, position, size, children] = ask(&element, names);
            let kind = kind(role.or(Ok(None)), subrole.or(Ok(None))).unwrap_or_default();
            if kind.is_secret() {
                fields.extend(area(position, size).ok().flatten());
                continue;
            }
            let children = elements(children).ok().flatten().unwrap_or_default();
            match kind.role == WEB_AREA {
                true => pages.push(children),
                false => others.push(children),
            }
        }
        // The last ones are next: passwords are asked for in pages, and what
        // is around them can use up the budget.
        left.extend(others);
        left.extend(pages);
    }
    fields
}

#[cfg(test)]
mod tests {
    use std::slice;
    use std::sync::Arc;

    use freefall_system::testing::FakeElement;
    use freefall_system::{Attribute, Unanswered};

    use super::*;
    use crate::budget::testing::never;

    fn password(x: f64) -> Arc<FakeElement> {
        FakeElement::new("AXTextField")
            .with("AXSubrole", Attribute::Text("AXSecureTextField".into()))
            .placed(place(x))
    }

    fn place(x: f64) -> Rect {
        Rect::new(x, 10.0, 100.0, 20.0)
    }

    fn group(children: &[Arc<FakeElement>]) -> Arc<FakeElement> {
        FakeElement::new("AXGroup").around(children)
    }

    fn app(windows: &[Arc<FakeElement>]) -> Handle {
        let windows = windows.iter().map(|window| window.clone() as Handle).collect();
        FakeElement::new("AXApplication").with("AXWindows", Attribute::Elements(windows))
    }

    fn scan_all(app: &Handle) -> Vec<Rect> {
        scan(app, Budget::new(ELEMENTS, &never))
    }

    #[test]
    fn password_fields_are_found_in_every_window() {
        let window = |children: &[Arc<FakeElement>]| FakeElement::new("AXWindow").around(children);
        let by_role = FakeElement::new("AXSecureTextField").placed(place(3.0));
        let plain = FakeElement::new("AXTextField").placed(place(9.0));
        let app = app(&[
            window(&[group(&[password(1.0), plain])]),
            window(&[password(2.0), by_role]),
        ]);
        let mut fields = scan_all(&app);
        fields.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(fields, [place(1.0), place(2.0), place(3.0)]);
        let bare: Handle = FakeElement::new("AXApplication");
        assert!(scan_all(&bare).is_empty());
    }

    #[test]
    fn a_silence_hides_no_other_field() {
        let role_unknown = password(1.0).silent_on("AXRole", Unanswered::NoReply);
        let nowhere = password(2.0).silent_on("AXPosition", Unanswered::NoReply);
        let hangs = group(&[]).silent_on("AXChildren", Unanswered::NoReply);
        let app = app(&[group(&[role_unknown, nowhere, hangs, password(4.0)])]);
        assert_eq!(scan_all(&app), [place(1.0), place(4.0)]);
    }

    #[test]
    fn nothing_in_a_password_field_is_read() {
        let letters = FakeElement::new("AXStaticText");
        scan_all(&app(&[password(1.0).around(slice::from_ref(&letters))]));
        assert_eq!(letters.reads(), 0);
    }

    #[test]
    fn pages_are_looked_at_before_what_is_around_them() {
        let page = FakeElement::new(WEB_AREA).around(&[group(&[password(1.0)])]);
        let bar = || group(&(0..50).map(|_| group(&[])).collect::<Vec<_>>());
        let app = app(&[group(&[bar(), page, bar()])]);
        // The window, the three in it, the group in the page and the field.
        assert_eq!(scan(&app, Budget::new(6, &never)), [place(1.0)]);
        assert!(scan(&app, Budget::new(5, &never)).is_empty());
    }
}
