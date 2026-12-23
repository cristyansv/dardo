//! Text into a field through accessibility: no keys, no pointer, and the
//! user's own focus stays where it is.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use freefall_lines::keys::Key;
use freefall_protocol::NotDone;
use freefall_system::{Attribute, Facts, Handle};

use crate::brake::Ticket;
use crate::order::Refusal;

/// An app with a web page inside says yes at once and shows the text a
/// moment later. Keys sent in between would type it twice.
const LOOKS: usize = 20;
const LOOK: Duration = Duration::from_millis(10);

/// Whether the text is in the field. When it is not, nothing of it is, and
/// keys may try. What is in a field for a password is not read.
pub fn insert(field: &Handle, facts: &Facts, text: &str, ticket: &Ticket) -> bool {
    if text.is_empty() {
        return false;
    }
    let is_secret = facts.is_secret();
    let read = |name| if is_secret { None } else { field.text(name) };
    let before = read("AXValue");
    let selected = read("AXSelectedText").unwrap_or_default();
    // Many fields write it their own way, like a card number in groups. So it
    // is there as soon as the field holds anything else, or does not say.
    let has_changed = |after: Option<&str>| after != before.as_deref();
    let written = |name, value: &str| {
        field.can_set(name)
            && ticket.holds()
            && field.set(name, Attribute::Text(value.into()))
            && (is_secret || shows(field, ticket, has_changed))
    };
    // Over the selection, at the caret, like typing.
    let is_there = normal(&selected) == normal(text);
    if !is_secret && is_there || written("AXSelectedText", text) {
        return true;
    }
    let before = before.as_deref().unwrap_or_default();
    // An empty editor of a web page says it holds one line.
    let is_empty = matches!(before, "\n" | "\r\n") && !text.starts_with('\n');
    let whole = if is_empty {
        text.into()
    } else {
        format!("{before}{text}")
    };
    written("AXValue", &whole)
}

/// Editors change what they were given: another end of line, a space that
/// does not break.
fn normal(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\u{a0}', " ")
}

/// `is_right`: of what the field holds, when it says so.
fn shows(field: &Handle, ticket: &Ticket, is_right: impl Fn(Option<&str>) -> bool) -> bool {
    (0..=LOOKS).any(|look| {
        let goes_on = look == 0 || ticket.rest(LOOK);
        goes_on && is_right(field.value().as_deref())
    })
}

/// Everything in a field, selected, and seen to be. An app in the background
/// can ignore cmd+a, and the next text would go after the old one.
pub struct Selection {
    field: Handle,
    length: usize,
    /// Of the text, which is not kept.
    print: u64,
}

pub fn is_select_all(keys: &[Key]) -> bool {
    matches!(keys, ["cmd" | "rightcmd", "a"] | ["a", "cmd" | "rightcmd"])
}

/// The field that keys go to, when it is one to write in and no password.
pub fn open_field(app: &Handle) -> Option<Handle> {
    let field = app.focused()?;
    let facts = field.facts()?;
    let is_open = facts.takes_text() && !facts.is_secret() && facts.enabled;
    (is_open && field.pid() == app.pid()).then_some(field)
}

impl Selection {
    pub fn all(field: Handle, ticket: &Ticket) -> Result<Selection, Refusal> {
        let Some(value) = field.value() else {
            return Err(Refusal::new(NotDone::StaleTarget));
        };
        let length = value.encode_utf16().count();
        let is_set = field.can_set("AXSelectedTextRange")
            && ticket.holds()
            && field.set("AXSelectedTextRange", Attribute::Range(0, length));
        if !is_set || selected(&field) != Some((0, length)) {
            return Err(Refusal::new(NotDone::SelectionUnverified));
        }
        Ok(Selection {
            field,
            length,
            print: print(&value),
        })
    }

    /// Puts the text in its place, only if all is as it was when it was
    /// selected. `wanted`: the element the text is for, when the agent said.
    pub fn replace(self, app: &Handle, wanted: Option<&Handle>, text: &str, ticket: &Ticket) -> Result<(), Refusal> {
        let is_it = |other: &Handle| self.field.is(&**other);
        let as_it_was = open_field(app).as_ref().is_some_and(is_it)
            && wanted.is_none_or(is_it)
            && self.field.value().is_some_and(|value| print(&value) == self.print)
            && selected(&self.field) == Some((0, self.length));
        if !as_it_was {
            return Err(Refusal::new(NotDone::StaleTarget));
        }
        let name = ["AXSelectedText", "AXValue"]
            .into_iter()
            .find(|name| self.field.can_set(name));
        let is_written = name.is_some_and(|name| ticket.holds() && self.field.set(name, Attribute::Text(text.into())));
        let is_right = |value: Option<&str>| value.is_none_or(|value| normal(value) == normal(text));
        if is_written && shows(&self.field, ticket, is_right) {
            return Ok(());
        }
        // Not once more: it may be there, and would be there twice.
        Err(Refusal::new(NotDone::ReplacementUnverified))
    }
}

fn selected(field: &Handle) -> Option<(usize, usize)> {
    field.get("AXSelectedTextRange")?.range()
}

fn print(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_system::testing::FakeElement;

    use super::*;
    use crate::brake::Brake;

    fn field(value: &str) -> Arc<FakeElement> {
        FakeElement::new("AXTextField").of(42).holding(value)
    }

    fn typed_until(field: &Arc<FakeElement>, text: &str, ticket: &Ticket) -> bool {
        let field: Handle = field.clone();
        insert(&field, &field.facts().unwrap(), text, ticket)
    }

    fn typed(field: &Arc<FakeElement>, text: &str) -> bool {
        typed_until(field, text, &Brake::default().ticket())
    }

    fn value(field: &Arc<FakeElement>) -> String {
        (field.clone() as Handle).value().unwrap()
    }

    #[test]
    fn a_text_goes_where_the_caret_is() {
        let field = field("Hello world")
            .writing()
            .with("AXSelectedTextRange", Attribute::Range(5, 0));
        assert!(typed(&field, " big"));
        assert_eq!(value(&field), "Hello big world");
        assert_eq!(field.done(), ["AXSelectedText = \" big\""], "once");
    }

    #[test]
    fn a_text_that_shows_late_is_not_typed_again() {
        let field = field("\n").writing().late(2);
        assert!(typed(&field, "Push to talk works."));
        assert_eq!(field.done().len(), 1);
    }

    #[test]
    fn a_field_that_only_takes_a_whole_value_keeps_what_it_had() {
        let field = field("one\n").taking(&["AXValue"]);
        assert!(typed(&field, "two"));
        assert_eq!(value(&field), "one\ntwo");
    }

    #[test]
    fn an_empty_editor_of_a_web_page_does_not_start_with_a_line() {
        for empty in ["\n", "\r\n"] {
            let field = field(empty).taking(&["AXValue"]);
            assert!(typed(&field, "Hello"));
            assert_eq!(value(&field), "Hello");
        }
        let field = field("\n").taking(&["AXValue"]);
        assert!(typed(&field, "\nHello"));
        assert_eq!(value(&field), "\n\nHello", "the agent wrote that line");
    }

    #[test]
    fn a_field_that_ignores_it_is_left_to_the_keys() {
        let field = field("").deaf_to(&["AXSelectedText", "AXValue"]);
        assert!(!typed(&field, "hello"));
        assert_eq!(field.done().len(), 2, "both ways were tried");
        assert!(
            !typed(&FakeElement::new("AXTextField"), "hello"),
            "and one that takes neither"
        );
        assert!(!typed(&field, ""));
    }

    #[test]
    fn a_stop_ends_the_wait_and_there_is_no_second_way() {
        let field = field("mine").deaf_to(&["AXSelectedText"]).writing();
        let brake = Brake::default();
        let (ticket, me) = (brake.ticket(), Arc::downgrade(&field));
        let _ = field.clone().meanwhile(move || {
            if me.upgrade().is_some_and(|field| !field.done().is_empty()) {
                brake.pull();
            }
        });
        assert!(!typed_until(&field, " and more", &ticket));
        assert!(field.reads() < LOOKS);
        assert_eq!(value(&field), "mine");
    }

    #[test]
    fn a_password_is_written_and_never_read() {
        let field = field("old")
            .with("AXSubrole", Attribute::Text("AXSecureTextField".into()))
            .writing();
        assert!(typed(&field, "secret"));
        assert_eq!(field.reads(), 1, "only what it is");
        assert_eq!(field.done(), ["AXSelectedText = \"secret\""]);
    }

    #[test]
    fn a_text_over_the_same_text_is_there_already() {
        let field = field("hello")
            .writing()
            .with("AXSelectedText", Attribute::Text("hello".into()));
        assert!(typed(&field, "hello"));
        assert_eq!(value(&field), "hello");
    }

    /// As fields for a card, a phone number or an amount do.
    #[test]
    fn a_text_that_the_field_writes_its_own_way_is_not_left_to_the_keys_too() {
        let in_groups = |text: &str| {
            let digits: String = text.chars().filter(char::is_ascii_digit).collect();
            let groups: Vec<_> = digits.as_bytes().chunks(4).collect();
            String::from_utf8(groups.join(&b' ')).unwrap()
        };
        for (before, after) in [("", "5678 90"), ("1234", "1234 5678 90")] {
            let field = field(before).writing().writing_as(in_groups);
            assert!(typed(&field, "567890"), "else the keys type it once more");
            assert_eq!((value(&field).as_str(), field.done().len()), (after, 1));
        }
    }

    #[test]
    fn a_text_that_its_app_is_busy_with_is_not_written_again() {
        let field = field("old").writing().busy_after_a_text();
        assert!(typed(&field, "new"));
        assert_eq!(field.done().len(), 1);
        let field = super::tests::field("old").writing().busy_after_a_text();
        let selection = select(&field).unwrap();
        assert_eq!(replace(selection, &field, "new"), Ok(()));
        assert!(field.reads() < LOOKS, "each look can take a second then");
    }

    #[test]
    fn a_field_that_never_says_what_it_holds_is_left_to_the_keys() {
        let field = FakeElement::new("AXTextField").taking(&["AXSelectedText"]);
        assert!(!typed(&field, "hello"));
    }

    fn app(field: &Arc<FakeElement>) -> Handle {
        FakeElement::new("AXApplication")
            .of(42)
            .with("AXFocusedUIElement", Attribute::Element(field.clone()))
    }

    fn select(field: &Arc<FakeElement>) -> Result<Selection, Refusal> {
        let field = open_field(&app(field)).expect("a field to write in");
        Selection::all(field, &Brake::default().ticket())
    }

    fn replace(selection: Selection, field: &Arc<FakeElement>, text: &str) -> Result<(), &'static str> {
        let replaced = selection.replace(&app(field), None, text, &Brake::default().ticket());
        replaced.map_err(|refused| match refused.error {
            std::borrow::Cow::Borrowed(error) => error,
            error => panic!("{error}"),
        })
    }

    #[test]
    fn a_whole_text_is_replaced_and_never_added_to() {
        let field = field("松竹🍎").writing();
        for text in ["海棠", "海棠"] {
            let selection = select(&field).unwrap();
            assert_eq!(replace(selection, &field, text), Ok(()));
            assert_eq!(value(&field), text);
        }
        let whole = super::tests::field("old").taking(&["AXSelectedTextRange", "AXValue"]);
        let selection = select(&whole).unwrap();
        assert_eq!(replace(selection, &whole, "new"), Ok(()));
        assert_eq!(value(&whole), "new");
    }

    #[test]
    fn nothing_is_written_when_the_field_is_not_as_it_was() {
        let selected = || {
            let field = field("海棠").writing();
            let selection = select(&field).unwrap();
            (selection, field)
        };
        let (selection, edited) = selected();
        assert_eq!(
            replace(selection, &edited.clone().holding("海风"), "x"),
            Err("stale_target"),
            "as long"
        );
        let (selection, moved) = selected();
        let moved = moved.with("AXSelectedTextRange", Attribute::Range(2, 0));
        assert_eq!(replace(selection, &moved, "x"), Err("stale_target"));
        let (selection, other) = (selected().0, field("海棠").writing());
        assert_eq!(
            replace(selection, &other, "x"),
            Err("stale_target"),
            "the focus is in another"
        );
        let (selection, same) = selected();
        let wanted: Handle = other;
        let ticket = Brake::default().ticket();
        let refused = selection.replace(&app(&same), Some(&wanted), "x", &ticket).unwrap_err();
        assert_eq!(refused.error, "stale_target", "the text was for another");
        assert_eq!(value(&same), "海棠");
    }

    #[test]
    fn an_app_that_says_yes_and_does_nothing_is_found_out() {
        let deaf = field("old").deaf_to(&["AXSelectedTextRange"]);
        assert_eq!(select(&deaf).err().unwrap().error, "selection_unverified");
        let field = field("old")
            .taking(&["AXSelectedTextRange"])
            .deaf_to(&["AXSelectedText", "AXValue"]);
        let selection = select(&field).unwrap();
        assert_eq!(replace(selection, &field, "new"), Err("replacement_unverified"));
        assert_eq!(field.done().len(), 2, "the selection and one try");
    }

    #[test]
    fn only_a_plain_field_with_the_focus_is_open() {
        let is_open = |field: Arc<FakeElement>| open_field(&app(&field)).is_some();
        assert!(is_open(field("")));
        assert!(!is_open(FakeElement::new("AXButton").of(42)));
        assert!(!is_open(
            field("").with("AXSubrole", Attribute::Text("AXSecureTextField".into()))
        ));
        assert!(!is_open(field("").with("AXEnabled", Attribute::Flag(false))));
        assert!(!is_open(FakeElement::new("AXTextField").of(7)), "of another process");
    }

    #[test]
    fn select_all_is_cmd_a_and_nothing_else() {
        assert!(is_select_all(&["cmd", "a"]) && is_select_all(&["rightcmd", "a"]));
        for keys in [&["cmd", "c"][..], &["cmd", "shift", "a"], &["a"], &["control", "a"]] {
            assert!(!is_select_all(keys), "{keys:?}");
        }
    }
}
