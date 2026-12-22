//! Whether a text typed now goes into something. On a page where no field has
//! the keys every letter is a shortcut, and in a mail program one of them
//! throws the mail away.

use freefall_system::{Facts, Handle};

use crate::secrets::WEB_AREA;

/// From the text in a field up to the field.
const PARENTS: usize = 3;

/// `None`: nobody can tell. A game, a terminal, a sheet and a list take keys
/// and are no fields. `around`: all that it is in.
pub(super) fn takes_text(focused: &Handle, facts: &Facts, around: &[(Handle, Facts)]) -> Option<bool> {
    match facts.role.as_str() {
        _ if is_field(facts) => Some(true),
        WEB_AREA => page_takes_text(focused, around),
        "AXButton" | "AXCheckBox" | "AXDisclosureTriangle" | "AXLink" | "AXRadioButton" | "AXTab" => Some(false),
        _ => None,
    }
}

fn is_field(facts: &Facts) -> bool {
    facts.takes_text() || facts.is_secret()
}

fn page_takes_text(page: &Handle, around: &[(Handle, Facts)]) -> Option<bool> {
    // All of it can be written in, as the body of a mail. WebKit says so by the
    // one, Chrome by the other.
    if page.can_set("AXValue") || page.can_set("AXSelectedTextRange") {
        return Some(true);
    }
    let caret = page.at_caret().ok()?;
    if page.focused().into_iter().chain(caret).any(is_in_field) {
        return Some(true);
    }
    // The page of an editor may keep to itself that it is one.
    let is_frame = around.iter().any(|(_, facts)| facts.role == WEB_AREA);
    let is_there = || !page.children().is_empty();
    (!is_frame && is_there() && says_what_takes_text(page)).then_some(false)
}

fn is_in_field(element: Handle) -> bool {
    element.outwards().take(1 + PARENTS).any(|(_, facts)| is_field(&facts))
}

/// WebKit and Chrome do. Firefox does not, so its page may be one to write in.
fn says_what_takes_text(page: &Handle) -> bool {
    page.can_set("AXCaretBrowsingEnabled") || page.get("ChromeAXNodeId").is_some()
}

#[cfg(test)]
mod tests {
    use std::slice;
    use std::sync::Arc;

    use freefall_system::testing::FakeElement;
    use freefall_system::{Attribute, Unanswered};

    use super::*;

    fn told(focused: &Arc<FakeElement>) -> Option<bool> {
        let focused: Handle = focused.clone();
        let mut outwards = focused.outwards();
        let (focused, facts) = outwards.next().unwrap();
        takes_text(&focused, &facts, &outwards.collect::<Vec<_>>())
    }

    fn text() -> Arc<FakeElement> {
        FakeElement::new("AXStaticText").holding("News")
    }

    /// One to read, in Chrome.
    fn page() -> Arc<FakeElement> {
        let page = FakeElement::new(WEB_AREA).with("ChromeAXNodeId", Attribute::Text("1".into()));
        page.around(&[text()])
    }

    #[test]
    fn a_field_takes_a_text_and_a_button_does_not() {
        for (role, takes) in [
            ("AXTextField", Some(true)),
            ("AXTextArea", Some(true)),
            ("AXSearchField", Some(true)),
            ("AXComboBox", Some(true)),
            ("AXSecureTextField", Some(true)),
            ("AXButton", Some(false)),
            ("AXCheckBox", Some(false)),
            ("AXLink", Some(false)),
            // A game, a terminal, a sheet, a list that jumps to what is typed.
            ("AXWindow", None),
            ("AXGroup", None),
            ("AXImage", None),
            ("AXCell", None),
            ("AXOutline", None),
            ("AXPopUpButton", None),
            ("AXMenu", None),
        ] {
            assert_eq!(told(&FakeElement::new(role)), takes, "{role}");
        }
        let password = Attribute::Text("AXSecureTextField".into());
        let password = FakeElement::new("AXGroup").with("AXSubrole", password);
        assert_eq!(told(&password), Some(true));
    }

    #[test]
    fn a_page_to_read_takes_none_and_one_to_write_in_does() {
        assert_eq!(told(&page()), Some(false));
        let safari = || {
            FakeElement::new(WEB_AREA)
                .taking(&["AXCaretBrowsingEnabled"])
                .around(&[text()])
        };
        assert_eq!(told(&safari()), Some(false));
        // The body of a mail in Mail, and the one of an editor in Chrome.
        assert_eq!(told(&safari().taking(&["AXValue"])), Some(true));
        assert_eq!(told(&page().taking(&["AXSelectedTextRange"])), Some(true));
    }

    #[test]
    fn a_field_of_the_page_may_have_the_keys() {
        let (field, written, read) = (FakeElement::new("AXTextArea"), text(), text());
        let around = |role: &str, inner: &Arc<FakeElement>| FakeElement::new(role).around(slice::from_ref(inner));
        let line = around("AXGroup", &around("AXGroup", &written));
        let _text = around("AXTextArea", &line);
        let _article = around("AXGroup", &read);
        for name in ["AXFocusedUIElement", "AXUIElementForTextMarker"] {
            for (inner, takes) in [(&field, true), (&written, true), (&read, false)] {
                let page = page().with(name, Attribute::Element(inner.clone()));
                assert_eq!(told(&page), Some(takes), "{name}");
            }
        }
    }

    #[test]
    fn where_nobody_can_tell_nobody_says_so() {
        let firefox = FakeElement::new(WEB_AREA).around(&[text()]);
        assert_eq!(told(&firefox), None, "it tells of no page that can be written in");
        assert_eq!(told(&page().around(&[])), None, "it is not there yet");
        let busy = page().silent_on("AXUIElementForTextMarker", Unanswered::NoReply);
        assert_eq!(told(&busy), None);
        let frame = page();
        let _around = page().around(&[FakeElement::new("AXGroup").around(slice::from_ref(&frame))]);
        assert_eq!(told(&frame), None);
    }
}
