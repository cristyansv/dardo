//! Whether a web page has a password field, for a page that does not say
//! where in it the keys go.

use freefall_system::Handle;

use super::ask::{ask, elements, kind};
use crate::budget::Budget;

/// A browser that finds this many text fields may have more.
const FIELDS: usize = 1000;
/// Elements read one by one, when the browser cannot search.
pub(crate) const ELEMENTS: usize = 3000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Clean,
    HasPassword,
    /// None so far, and there is more of it.
    TooLarge,
    /// Its app did not answer.
    Unknown,
}

pub(crate) fn check(page: &Handle, budget: Budget) -> Page {
    match page.text_fields(FIELDS) {
        Ok(Some(fields)) if fields.len() >= FIELDS => Page::TooLarge,
        Ok(Some(fields)) => check_fields(&fields),
        Ok(None) => walk(page, budget),
        Err(_) => Page::Unknown,
    }
}

fn check_fields(fields: &[Handle]) -> Page {
    for field in fields {
        let [role, subrole] = ask(field, ["AXRole", "AXSubrole"]);
        match kind(role, subrole) {
            Ok(kind) if kind.is_secret() => return Page::HasPassword,
            Ok(_) => {}
            Err(_) => return Page::Unknown,
        }
    }
    Page::Clean
}

fn walk(page: &Handle, mut budget: Budget) -> Page {
    let mut left = vec![page.clone()];
    while let Some(element) = left.pop() {
        if !budget.take() {
            return Page::TooLarge;
        }
        let [role, subrole, children] = ask(&element, ["AXRole", "AXSubrole", "AXChildren"]);
        match (kind(role, subrole), elements(children)) {
            (Ok(kind), _) if kind.is_secret() => return Page::HasPassword,
            (Ok(_), Ok(children)) => left.extend(children.into_iter().flatten()),
            (Err(_), _) | (_, Err(_)) => return Page::Unknown,
        }
    }
    Page::Clean
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::slice;
    use std::sync::Arc;

    use freefall_system::testing::FakeElement;
    use freefall_system::{Attribute, Unanswered};

    use super::super::ask::WEB_AREA;
    use super::*;
    use crate::budget::testing::never;

    fn field() -> Arc<FakeElement> {
        FakeElement::new("AXTextField")
    }

    fn password() -> Arc<FakeElement> {
        field().with("AXSubrole", Attribute::Text("AXSecureTextField".into()))
    }

    fn searched(fields: &[Arc<FakeElement>]) -> Arc<FakeElement> {
        let found = fields.iter().map(|field| field.clone() as Handle).collect();
        FakeElement::new(WEB_AREA).with("AXUIElementsForSearchPredicate", Attribute::Elements(found))
    }

    fn check_all(page: &Arc<FakeElement>) -> Page {
        let page: Handle = page.clone();
        check(&page, Budget::new(ELEMENTS, &never))
    }

    #[test]
    fn a_browser_that_can_search_is_asked_only_that() {
        assert_eq!(check_all(&searched(&[field(), password()])), Page::HasPassword);
        assert_eq!(check_all(&searched(&[field()])), Page::Clean);
        let none = searched(&[]).around(&[password()]);
        assert_eq!(check_all(&none), Page::Clean);
        assert_eq!(none.reads(), 1, "its elements are not walked");
    }

    #[test]
    fn a_search_that_fails_or_never_ends_clears_nothing() {
        let hangs = searched(&[]).silent_on("AXUIElementsForSearchPredicate", Unanswered::NoReply);
        assert_eq!(check_all(&hangs), Page::Unknown);
        let unsure = field().silent_on("AXSubrole", Unanswered::NoReply);
        assert_eq!(check_all(&searched(&[field(), unsure])), Page::Unknown);
        let many: Vec<_> = (0..FIELDS + 5).map(|_| field()).collect();
        assert_eq!(check_all(&searched(&many)), Page::TooLarge);
        assert_eq!(check_all(&searched(&many[..FIELDS - 1])), Page::Clean);
    }

    #[test]
    fn without_a_search_the_page_is_walked() {
        let group = |children: &[Arc<FakeElement>]| FakeElement::new("AXGroup").around(children);
        let page = |children: &[Arc<FakeElement>]| FakeElement::new(WEB_AREA).around(children);
        assert_eq!(check_all(&page(&[group(&[field()]), group(&[])])), Page::Clean);
        assert_eq!(
            check_all(&page(&[group(&[field()]), group(&[password()])])),
            Page::HasPassword
        );
        let hangs = group(&[]).silent_on("AXChildren", Unanswered::NoReply);
        assert_eq!(check_all(&page(&[group(&[field()]), hangs])), Page::Unknown);
        let unsure = field().silent_on("AXRole", Unanswered::Failed);
        assert_eq!(check_all(&page(&[unsure])), Page::Unknown);
    }

    #[test]
    fn nothing_in_a_password_field_is_read() {
        let letters = FakeElement::new("AXStaticText");
        let page = FakeElement::new(WEB_AREA).around(&[password().around(slice::from_ref(&letters))]);
        assert_eq!(check_all(&page), Page::HasPassword);
        assert_eq!(letters.reads(), 0);
    }

    #[test]
    fn a_page_that_is_too_large_is_not_clean() {
        let groups: Vec<_> = (0..47).map(|_| FakeElement::new("AXGroup")).collect();
        let page: Handle = FakeElement::new(WEB_AREA).around(&groups);
        assert_eq!(check(&page, Budget::new(48, &never)), Page::Clean);
        assert_eq!(check(&page, Budget::new(47, &never)), Page::TooLarge);
        let looks = Cell::new(0);
        let late = || {
            looks.set(looks.get() + 1);
            looks.get() > 3
        };
        assert_eq!(check(&page, Budget::new(48, &late)), Page::TooLarge);
    }
}
