//! What an app asks in front of the user, in a window of its own, in one that
//! hangs on another or in a web page. And what says no to it.

use std::collections::{HashSet, VecDeque};
use std::iter::{from_fn, successors};
use std::path::Path;
use std::sync::LazyLock;

use freefall_lines::called::plain;
use freefall_system::{Answer, Attribute, Facts, Handle, Unanswered};
use objc2::rc::autoreleasepool;
use objc2_foundation::ns_string;

use crate::bundle;

/// The most elements of a question to look at. An alert has ten of them, and one
/// that shows what is in a folder has thousands.
const MOST: usize = 150;

const APPKIT: &str = "/System/Library/Frameworks/AppKit.framework";

/// What the Mac writes on the button that says no, in each of its languages.
static CANCEL: LazyLock<HashSet<String>> = LazyLock::new(|| {
    autoreleasepool(|_| {
        let languages = bundle::translations(Path::new(APPKIT), "Common").into_iter();
        let words = languages.filter_map(|words| bundle::text(&words, ns_string!("Cancel")));
        words.map(|word| plain(&word)).collect()
    })
});

pub struct Question {
    pub element: Handle,
    /// The button that says no. `None`: it has none, and the keys go to nothing
    /// else, so an Escape is for it.
    pub button: Option<Handle>,
}

/// The window is a question itself, or one hangs on it.
pub fn asks(window: &Handle) -> bool {
    let last = last_on(window);
    has_all_keys(&last) || is_dialog(&last)
}

/// What the app asks in front of the user. The error: it does not say.
pub fn asked_by(app: &Handle) -> Answer<Question> {
    let mut told = app
        .ask(&["AXFocusedWindow", "AXMainWindow", "AXFocusedUIElement"])
        .into_iter();
    let mut next = || match told.next() {
        Some(Err(Unanswered::Failed)) | None => Ok(None),
        Some(answer) => answer.map(|told| told.and_then(Attribute::element)),
    };
    let (focused, main, keys) = (next()?, next()?, next()?);
    let on_window = focused.or(main).and_then(|window| Question::on(&window));
    Ok(on_window.or_else(|| Question::around(keys?)))
}

impl Question {
    fn on(window: &Handle) -> Option<Question> {
        let element = last_on(window);
        let (has_all_keys, is_dialog) = (has_all_keys(&element), is_dialog(&element));
        if !has_all_keys && !is_dialog {
            return None;
        }
        let button = button_of(&element);
        // A window without a title bar can say that it is a dialog, and a terminal
        // can be in it. An Escape would stop what runs there.
        (has_all_keys || button.is_some()).then_some(Question { element, button })
    }

    /// Of a web page: the dialog that the keys are in. A mail or an entry that
    /// somebody writes can be in one, and is no question.
    fn around(keys: Handle) -> Option<Question> {
        let writes = keys.facts().is_some_and(|facts| facts.takes_text());
        let is_dialog = |facts: &Facts| matches!(&*facts.subrole, "AXApplicationDialog" | "AXApplicationAlertDialog");
        let (element, _) = keys.outwards().find(|(_, facts)| is_dialog(facts))?;
        (!holds_a_long_text(&element, writes)).then_some(Question { element, button: None })
    }

    /// Somebody may have written something in it. In one that has too much in it
    /// to look at, too.
    pub fn may_hold_a_text(&self) -> bool {
        let mut inside = inside(&self.element);
        let is_field = |(_, facts): (Handle, Facts)| facts.takes_text() || facts.is_secret();
        inside.by_ref().take(MOST).any(is_field) || inside.next().is_some()
    }
}

/// There is something in a field for more than a line. `writes`: they are at it,
/// so what nobody has looked at counts, too.
fn holds_a_long_text(question: &Handle, writes: bool) -> bool {
    let mut inside = inside(question);
    let is_text = |(element, facts): (Handle, Facts)| {
        let text = (facts.role == "AXTextArea").then(|| element.text("AXValue"));
        text.flatten().is_some_and(|text| !text.trim().is_empty())
    };
    inside.by_ref().take(MOST).any(is_text) || writes && inside.next().is_some()
}

/// Of the sheets that hang on the window, one on the other, the last. Without
/// any it is the window.
fn last_on(window: &Handle) -> Handle {
    let next = |on: &Handle| on.children().into_iter().find(is_sheet);
    let last = successors(Some(window.clone()), next).last();
    last.unwrap_or_else(|| window.clone())
}

fn is_sheet(element: &Handle) -> bool {
    element.text("AXRole").as_deref() == Some("AXSheet")
}

/// Nothing else in the app gets any while it is there.
fn has_all_keys(element: &Handle) -> bool {
    is_sheet(element) || matches!(element.get("AXModal"), Some(Attribute::Flag(true)))
}

fn is_dialog(window: &Handle) -> bool {
    matches!(window.text("AXSubrole").as_deref(), Some("AXDialog" | "AXSystemDialog"))
}

/// The one that the app names, else one that is called so.
fn button_of(question: &Handle) -> Option<Handle> {
    let named = question.element("AXCancelButton");
    let named = named.filter(|button| button.facts().is_some_and(|facts| facts.enabled));
    let says_no = |facts: &Facts| {
        let is_on = facts.role == "AXButton" && facts.enabled;
        is_on
            && [&facts.title, &facts.label]
                .iter()
                .any(|name| CANCEL.contains(&plain(name)))
    };
    let called_so = || inside(question).take(MOST).find(|(_, facts)| says_no(facts));
    named.or_else(|| Some(called_so()?.0))
}

/// Itself and all that is in it, what is further in later.
fn inside(question: &Handle) -> impl Iterator<Item = (Handle, Facts)> {
    let mut left = VecDeque::from([question.clone()]);
    from_fn(move || {
        loop {
            let element = left.pop_front()?;
            let Some((facts, children)) = element.facts_and("AXChildren") else {
                continue;
            };
            if !facts.is_secret() {
                left.extend(children.and_then(Attribute::elements).unwrap_or_default());
            }
            return Some((element, facts));
        }
    })
}

#[cfg(test)]
mod tests {
    use std::slice;
    use std::sync::Arc;

    use freefall_system::testing::FakeElement;

    use super::*;

    fn text(text: &str) -> Attribute {
        Attribute::Text(text.into())
    }

    fn button(name: &str) -> Arc<FakeElement> {
        FakeElement::new("AXButton").titled(name)
    }

    /// Of that kind, and with these in it.
    fn window(subrole: &str, inside: &[Arc<FakeElement>]) -> Arc<FakeElement> {
        FakeElement::new("AXWindow")
            .with("AXSubrole", text(subrole))
            .with("AXModal", Attribute::Flag(false))
            .around(inside)
    }

    fn modal(window: Arc<FakeElement>) -> Arc<FakeElement> {
        window.with("AXModal", Attribute::Flag(true))
    }

    fn sheet(inside: &[Arc<FakeElement>]) -> Arc<FakeElement> {
        FakeElement::new("AXSheet").around(inside)
    }

    fn app(window: &Arc<FakeElement>) -> Handle {
        FakeElement::new("AXApplication").with("AXFocusedWindow", Attribute::Element(window.clone()))
    }

    fn asked(window: &Arc<FakeElement>) -> Option<Question> {
        asked_by(&app(window)).unwrap()
    }

    /// What is written on the button that says no. Nothing: an Escape does.
    fn no(window: Arc<FakeElement>) -> Option<String> {
        let question = asked(&window)?;
        assert!(asks(&(window as Handle)));
        Some(question.button.and_then(|no| no.text("AXTitle")).unwrap_or_default())
    }

    #[test]
    fn a_question_has_all_keys_or_is_a_dialog_with_a_button_for_no() {
        let inside = [button("Terminate"), button("Cancel")];
        let (cancel, escape) = (Some("Cancel".into()), Some(String::new()));
        assert_eq!(no(sheet(&inside)), cancel);
        assert_eq!(no(sheet(&[button("OK")])), escape);
        assert_eq!(no(modal(window("AXDialog", &inside))), cancel);
        assert_eq!(no(modal(window("AXStandardWindow", &[]))), escape);
        for subrole in ["AXDialog", "AXSystemDialog"] {
            assert_eq!(no(window(subrole, &inside)), cancel, "{subrole}");
            // A terminal can be in such a window.
            let bare = window(subrole, &[FakeElement::new("AXTextArea")]);
            assert_eq!(no(bare), None, "{subrole}");
        }
        for subrole in ["AXStandardWindow", "AXFloatingWindow", "AXUnknown"] {
            assert_eq!(no(window(subrole, &inside)), None, "{subrole}");
        }
    }

    #[test]
    fn of_several_sheets_the_last_one_is_asked() {
        let last = sheet(&[button("Cancel")]);
        let first = sheet(&[button("Cancel"), last.clone()]);
        let window = window("AXStandardWindow", &[button("Cancel"), first.clone()]);
        // Its app may name the window that they hang on, or one of them.
        for named in [&window, &first, &last] {
            assert!(asked(named).unwrap().element.is(&*last));
        }
    }

    #[test]
    fn the_button_is_the_one_that_the_app_names() {
        let (later, cancel) = (button("Not Now"), button("Cancel"));
        let named = |by: &Arc<FakeElement>| by.clone().with("AXCancelButton", Attribute::Element(later.clone()));
        assert_eq!(
            no(named(&sheet(&[cancel.clone(), later.clone()]))).as_deref(),
            Some("Not Now")
        );
        let _off = later.clone().with("AXEnabled", Attribute::Flag(false));
        assert_eq!(no(named(&sheet(&[cancel, later.clone()]))).as_deref(), Some("Cancel"));
    }

    #[test]
    fn or_the_one_that_the_mac_calls_so_in_any_of_its_languages() {
        for name in [
            "Cancel",
            "Cancelar",
            "Abbrechen",
            "ANNULER",
            "Annulla",
            "Cancel·la",
            "Отменить",
            "إلغاء",
            "取消",
            "キャンセル",
        ] {
            let deep = FakeElement::new("AXGroup").around(&[button("OK"), button(name)]);
            assert_eq!(no(sheet(&[button("Help"), deep])).as_deref(), Some(name));
        }
        // Many have their name only for a screen reader.
        let icon = FakeElement::new("AXButton").with("AXDescription", text("cancel"));
        assert!(asked(&sheet(&[icon])).unwrap().button.is_some());
        let off = button("Cancel").with("AXEnabled", Attribute::Flag(false));
        let choice = FakeElement::new("AXRadioButton").titled("Cancel");
        for other in [button("Cancel the order"), button("Close"), button(""), off, choice] {
            assert_eq!(no(sheet(&[other])).as_deref(), Some(""));
        }
    }

    #[test]
    fn a_dialog_of_a_page_is_one_while_the_keys_are_in_it() {
        for (subrole, is_one) in [
            ("AXApplicationDialog", true),
            ("AXApplicationAlertDialog", true),
            ("AXLandmarkMain", false),
        ] {
            let field = FakeElement::new("AXTextField");
            let form = FakeElement::new("AXGroup").around(slice::from_ref(&field));
            let dialog = FakeElement::new("AXGroup").with("AXSubrole", text(subrole));
            let dialog = dialog.around(&[form, button("Cancel")]);
            let search = FakeElement::new("AXTextField");
            let page = FakeElement::new("AXWebArea").around(&[search.clone(), dialog.clone()]);
            let window = window("AXStandardWindow", &[page]);
            let with_keys = |keys: &Arc<FakeElement>| {
                let app = FakeElement::new("AXApplication")
                    .with("AXFocusedWindow", Attribute::Element(window.clone()))
                    .with("AXFocusedUIElement", Attribute::Element(keys.clone()));
                asked_by(&(app as Handle)).unwrap()
            };
            let question = with_keys(&field);
            assert_eq!(question.is_some(), is_one, "{subrole}");
            assert!(question.is_none_or(|it| it.element.is(&*dialog) && it.button.is_none()));
            assert!(with_keys(&search).is_none(), "they are elsewhere in the page");
        }
    }

    #[test]
    fn a_mail_that_is_being_written_in_a_page_is_no_question() {
        let is_one = |body: &str, keys_in: usize, others: usize| {
            let body = FakeElement::new("AXTextArea").with("AXValue", text(body));
            let inside = [FakeElement::new("AXTextField"), button("Send"), body];
            let texts = vec![FakeElement::new("AXStaticText"); others];
            let dialog = FakeElement::new("AXGroup").with("AXSubrole", text("AXApplicationDialog"));
            let _dialog = dialog.around(&[inside.to_vec(), texts].concat());
            let app = FakeElement::new("AXApplication")
                .with("AXFocusedUIElement", Attribute::Element(inside[keys_in].clone()));
            asked_by(&(app as Handle)).unwrap().is_some()
        };
        for keys in 0..3 {
            assert!(is_one(" \n", keys, 0), "nothing is written yet");
            assert!(!is_one("Dear Ana,\nthank you", keys, 0));
        }
        // Nobody has seen all of it.
        assert!(!is_one("", 0, MOST) && !is_one("", 2, MOST));
        assert!(is_one("", 1, MOST), "they do not write");
    }

    fn may_hold_a_text(inside: &[Arc<FakeElement>]) -> bool {
        asked(&sheet(inside)).unwrap().may_hold_a_text()
    }

    #[test]
    fn a_text_may_be_in_any_field_and_in_what_nobody_looks_through() {
        assert!(!may_hold_a_text(&[FakeElement::new("AXStaticText"), button("OK")]));
        for role in [
            "AXTextField",
            "AXTextArea",
            "AXSearchField",
            "AXComboBox",
            "AXSecureTextField",
        ] {
            let form = FakeElement::new("AXGroup").around(&[FakeElement::new(role)]);
            assert!(may_hold_a_text(&[button("OK"), form]), "{role}");
        }
        let texts = |many| vec![FakeElement::new("AXStaticText"); many];
        assert!(!may_hold_a_text(&texts(MOST - 1)), "and the sheet itself");
        assert!(may_hold_a_text(&texts(MOST)));
    }

    #[test]
    fn nobody_looks_into_a_password() {
        let dots = button("Cancel");
        let password = FakeElement::new("AXSecureTextField").around(slice::from_ref(&dots));
        assert_eq!(no(sheet(&[password])).as_deref(), Some(""));
        assert_eq!(dots.reads(), 0);
    }

    #[test]
    fn a_silence_is_told_from_no_question() {
        let app = |why| {
            let window = window("AXStandardWindow", &[]);
            let app = FakeElement::new("AXApplication").with("AXMainWindow", Attribute::Element(window));
            asked_by(&(app.silent_on("AXFocusedWindow", why) as Handle)).map(|asked| asked.is_some())
        };
        assert_eq!(app(Unanswered::NoReply), Err(Unanswered::NoReply));
        assert_eq!(app(Unanswered::Failed), Ok(false), "it has no such thing");
        let empty: Handle = FakeElement::new("AXApplication");
        assert!(asked_by(&empty).unwrap().is_none());
    }
}
