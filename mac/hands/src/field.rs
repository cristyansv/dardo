//! Text into a field through accessibility: no keys, no pointer, and the
//! user's own focus stays where it is.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use freefall_lines::keys::Key;
use freefall_protocol::NotDone;
use freefall_system::{Attribute, Facts, Handle};
use freefall_text::text::lower;
use freefall_text::unicode::without_marks;

use crate::brake::Ticket;
use crate::order::Refusal;
use crate::view::{DEEP, PAGE};

/// An app with a web page inside says yes at once and shows the text a
/// moment later. Keys sent in between would type it twice.
const LOOKS: usize = 20;
const LOOK: Duration = Duration::from_millis(10);

/// Whether the text is in the field. When nobody can tell, keys may try. What is
/// in a field for a password is not read.
pub fn insert(field: &Handle, facts: &Facts, text: &str, ticket: &Ticket) -> bool {
    if text.is_empty() {
        return false;
    }
    let is_secret = facts.is_secret();
    let read = |name| if is_secret { None } else { field.text(name) };
    let before = read("AXValue");
    // An app that is busy with the text says nothing for a while.
    let was_told = before.is_some();
    if !is_secret && wants_keys(field, facts, before.as_deref()) {
        return false;
    }
    let selected = read("AXSelectedText").unwrap_or_default();
    let set = |name, value: &str| ticket.holds() && field.set(name, Attribute::Text(value.into()));
    // Over the selection, at the caret, like typing.
    if field.can_set("AXSelectedText") {
        if !is_secret && normal(&selected) == normal(text) {
            return true;
        }
        if set("AXSelectedText", text) {
            let had = before.as_deref().unwrap_or_default();
            let is_right = |after: &str| has_taken(had, &selected, text, after);
            if is_secret || shows(field, ticket, is_right).unwrap_or(was_told) {
                return true;
            }
            // It holds something else by now, which the whole would undo.
            if read("AXValue") != before {
                return false;
            }
        }
    }
    let before = before.as_deref().unwrap_or_default();
    // An empty editor of a web page says it holds one line.
    let is_empty = matches!(before, "\n" | "\r\n") && !text.starts_with('\n');
    let whole = if is_empty {
        text.into()
    } else {
        format!("{before}{text}")
    };
    // A terminal says yes and does nothing, and what runs in it changes what it
    // shows at any time: only the text itself counts there, and no silence. In a
    // plain field of a page only the page writes, in its own way: "1,234" for 1234.
    let in_page = is_in_page(field);
    let plain = by_signs(text);
    let is_right = |after: &str| plain(after) == plain(&whole) || in_page && after != before;
    let is_there = || shows(field, ticket, is_right).unwrap_or(in_page && was_told);
    field.can_set("AXValue") && set("AXValue", &whole) && (is_secret || is_there())
}

/// Whether it is a rich text box of a web page, or may be one. Such a box shows
/// a text that is set and its page never hears of it: an editor drops it, or
/// keeps its button for sending off. `holds`: what is written in it.
fn wants_keys(field: &Handle, facts: &Facts, holds: Option<&str>) -> bool {
    // What is written in a rich one are elements in it. While nothing is, a
    // plain one with many lines looks the same.
    let is_blank = || holds.is_none_or(|text| text.trim().is_empty());
    let may_be_rich = facts.role == "AXTextArea" && is_blank() || !field.children().is_empty();
    may_be_rich && is_in_page(field)
}

fn is_in_page(field: &Handle) -> bool {
    field.clone().outwards().take(DEEP).any(|(_, facts)| facts.role == PAGE)
}

/// Whether the text went into what the field had, over what was selected. More
/// may come right after it, as in an address that is completed.
fn has_taken(had: &str, selected: &str, text: &str, has: &str) -> bool {
    let [had, selected, text, has] = [had, selected, text, has].map(by_letters(text));
    // Some say what they are for while they are empty.
    if has == text {
        return true;
    }
    let [had, selected, text, has] = [&had, &selected, &text, &has].map(|text| text.as_bytes());
    let same = had.iter().zip(has).take_while(|(one, other)| one == other).count();
    let same_end = had.iter().rev().zip(has.iter().rev());
    let same_end = same_end.take_while(|(one, other)| one == other).count();
    (0..=same).any(|start| {
        let after = had.len().checked_sub(start + selected.len());
        after.is_some_and(|after| after <= same_end && start + text.len() + after <= has.len())
            && had[start..].starts_with(selected)
            && has[start..].starts_with(text)
    })
}

/// How to compare what has this text in it. Fields break lines their own way,
/// but a text of spaces alone is lost without them.
fn by_signs(text: &str) -> fn(&str) -> String {
    match text.trim().is_empty() {
        true => normal,
        false => |text| text.split_whitespace().collect(),
    }
}

/// The same for a field that writes it its own way, like a card number in
/// groups: only the letters and digits count, if there are any.
fn by_letters(text: &str) -> fn(&str) -> String {
    match text.contains(char::is_alphanumeric) {
        true => |text| {
            let bare = without_marks(&lower(text));
            bare.chars().filter(|letter| letter.is_alphanumeric()).collect()
        },
        false => by_signs(text),
    }
}

/// Editors change what they were given: another end of line, a space that
/// does not break.
fn normal(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\u{a0}', " ")
}

/// `is_right`: of what the field holds. `None`: it does not say.
fn shows(field: &Handle, ticket: &Ticket, is_right: impl Fn(&str) -> bool) -> Option<bool> {
    for look in 0..=LOOKS {
        if look > 0 && !ticket.rest(LOOK) {
            break;
        }
        if is_right(&field.value()?) {
            return Some(true);
        }
    }
    Some(false)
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
    /// `false`: all is as it was, and the text has to come by keys.
    pub fn replace(self, app: &Handle, wanted: Option<&Handle>, text: &str, ticket: &Ticket) -> Result<bool, Refusal> {
        let is_it = |other: &Handle| self.field.is(&**other);
        let as_it_was = open_field(app).as_ref().is_some_and(is_it)
            && wanted.is_none_or(is_it)
            && selected(&self.field) == Some((0, self.length));
        let value = self.field.value().filter(|value| print(value) == self.print);
        let (Some(value), Some(facts), true) = (value, self.field.facts(), as_it_was) else {
            return Err(Refusal::new(NotDone::StaleTarget));
        };
        if wants_keys(&self.field, &facts, Some(&value)) {
            return Ok(false);
        }
        let name = ["AXSelectedText", "AXValue"]
            .into_iter()
            .find(|name| self.field.can_set(name));
        let is_written = name.is_some_and(|name| ticket.holds() && self.field.set(name, Attribute::Text(text.into())));
        let is_right = |value: &str| normal(value) == normal(text);
        // An app that is busy with the text says nothing for a while. A terminal
        // is busy with something else.
        let is_silent_with_it = name == Some("AXSelectedText");
        if is_written && shows(&self.field, ticket, is_right).unwrap_or(is_silent_with_it) {
            return Ok(true);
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
    use std::slice;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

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

    /// Says yes to a whole value and ignores it, as a terminal does. Each look
    /// finds the next of these screens.
    fn terminal(screens: &'static [&str]) -> Arc<FakeElement> {
        let field = FakeElement::new("AXTextArea").of(42).deaf_to(&["AXValue"]);
        let (me, looks) = (Arc::downgrade(&field), AtomicUsize::new(0));
        field.holding(screens[0]).meanwhile(move || {
            let look = looks.fetch_add(1, Ordering::Relaxed);
            if let Some(field) = me.upgrade() {
                field.holding(screens[look % screens.len()]);
            }
        })
    }

    /// Freefall said that it had typed, and the Return went to an empty line.
    #[test]
    fn a_terminal_that_changes_by_itself_did_not_take_the_text() {
        let screens: [&[&str]; 3] = [
            &["⠋ Working 9s\n❯ ", "⠙ Working 10s\n❯ ", "⠹ Working 11s\n❯ "],
            &["1. yes\n❯ ", "1. yes\n1. yes\n❯ ", "1. yes\n1. yes\n1. yes\n❯ "],
            // The text stands there from before.
            &["❯ go on\n⠋\n❯ ", "❯ go on\n⠙ y\n❯ "],
        ];
        for screens in screens {
            for text in ["go on", "1", "y", "yes", "?", " "] {
                assert!(!typed(&terminal(screens), text), "{text:?} in {screens:?}");
            }
        }
    }

    #[test]
    fn what_is_selected_in_a_terminal_is_not_typed_yet() {
        let field = terminal(&["$ ls\n$ "]).with("AXSelectedText", Attribute::Text("ls".into()));
        assert!(!typed(&field, "ls"));
    }

    #[test]
    fn a_terminal_that_says_nothing_any_more_did_not_take_the_text() {
        let field = field("$ ").deaf_to(&["AXValue"]).busy_after_a_text();
        assert!(!typed(&field, "ls"));
        assert!(field.reads() < LOOKS, "each look can take a second then");
    }

    #[test]
    fn a_field_has_taken_a_text_when_it_holds_it_and_what_it_had() {
        for (had, selected, text, has) in [
            ("Hello world", "", " big", "Hello big world"),
            ("hello", "", "hello", "helhellolo"),
            ("say hello now", "say hello now", "hello", "hello"),
            ("one two one", "one", "1", "one two 1"),
            ("", "", "1234", "1,234.00"),
            ("", "", "goo", "google.com"),
            ("Write a message", "", "Hi", "Hi"),
            ("", "", "an\u{303}o \"a\"", "AÑO “a”"),
            ("a b", "", "👍", "a 👍b"),
            ("ab", "", " ", "a\u{a0}b"),
        ] {
            assert!(has_taken(had, selected, text, has), "{text:?} in {has:?}");
        }
        for (had, text, has) in [
            ("9s", "1", "10s"),
            ("go on 1", "go on", "go on 2"),
            ("a", "👍", "a 👎"),
            ("ab", " ", "ab"),
            ("one", "two", "one three"),
        ] {
            assert!(!has_taken(had, "", text, has), "{text:?} in {has:?}");
        }
    }

    fn words(text: &str) -> Arc<FakeElement> {
        FakeElement::new("AXStaticText").holding(text)
    }

    /// As a browser tells of it. The page has to be kept: what is in it only
    /// knows it.
    fn in_a_page(field: &Arc<FakeElement>) -> Arc<FakeElement> {
        let group = FakeElement::new("AXGroup").around(slice::from_ref(field));
        FakeElement::new(PAGE)
            .with("group", Attribute::Element(group.clone()))
            .around(&[group])
    }

    /// Measured in Chrome: it shows a value that is set, and the page gets no
    /// event of it. A plain field gets one.
    #[test]
    fn a_rich_text_box_of_a_page_is_left_to_the_keys() {
        for (role, holds, inside, takes) in [
            ("AXTextArea", "Dear", &[words("Dear")][..], false),
            ("AXTextField", "Dear", &[words("Dear")], false),
            ("AXTextArea", "\n", &[FakeElement::new("AXGroup")], false),
            // They look alike.
            ("AXTextArea", "\n", &[], false),
            ("AXTextArea", "", &[], false),
            ("AXTextArea", "Dear", &[], true),
            ("AXTextField", "Dear", &[], true),
            ("AXTextField", "", &[], true),
        ] {
            let field = FakeElement::new(role).of(42).holding(holds).taking(&["AXValue"]);
            let field = field.deaf_to(&["AXSelectedText"]).around(inside);
            let _page = in_a_page(&field);
            assert_eq!(
                typed(&field, " Ana"),
                takes,
                "{role} with {holds:?} and {}",
                inside.len()
            );
            assert_eq!(field.done().is_empty(), !takes, "{role} with {holds:?}");
        }
    }

    /// A picture in a text of an app that is no page.
    #[test]
    fn what_is_in_a_text_of_an_app_is_in_nobodys_way() {
        let field = field("Dear").writing().around(&[FakeElement::new("AXImage")]);
        let _window = FakeElement::new("AXWindow").around(slice::from_ref(&field));
        assert!(typed(&field, " Ana"));
        assert_eq!(field.done(), ["AXSelectedText = \" Ana\""]);
    }

    #[test]
    fn all_of_a_rich_text_box_is_selected_for_the_keys() {
        let field = FakeElement::new("AXTextArea").of(42).holding("Dear").writing();
        let field = field.around(&[words("Dear")]);
        let _page = in_a_page(&field);
        let selection = select(&field).unwrap();
        assert_eq!(replace(selection, &field, "Ana"), Ok(false));
        assert_eq!(field.done(), ["AXSelectedTextRange = 4 from 0"]);
        let selection = select(&field).unwrap();
        let _ = field.clone().holding("Dear Ana");
        assert_eq!(replace(selection, &field, "Ana"), Err("stale_target"));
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

    /// In Chrome only a whole value does anything, and what the page makes of it is
    /// up to the page: an amount typed twice is another amount.
    #[test]
    fn what_a_page_writes_its_own_way_is_not_left_to_the_keys_too() {
        fn digits(text: &str) -> String {
            text.chars().filter(char::is_ascii_digit).collect()
        }
        type Form = fn(&str) -> String;
        let amount: Form = |text| {
            let digits = digits(text);
            let from_the_end: Vec<_> = digits.as_bytes().rchunks(3).rev().collect();
            String::from_utf8(from_the_end.join(&b',')).unwrap()
        };
        let phone: Form = |text| match digits(text) {
            digits if digits.len() > 6 => format!("({}) {}-{}", &digits[..3], &digits[3..6], &digits[6..]),
            digits => digits,
        };
        let expiry: Form = |text| match digits(text) {
            digits if digits.len() > 2 => format!("{}/{}", &digits[..2], &digits[2..]),
            digits => digits,
        };
        for (form, before, text, after) in [
            (amount, "", "1234", "1,234"),
            (amount, "1,234", "56", "123,456"),
            (phone, "", "3051234567", "(305) 123-4567"),
            (expiry, "", "1226", "12/26"),
        ] {
            let field = field(before).taking(&["AXValue"]).deaf_to(&["AXSelectedText"]);
            let field = field.writing_as(form);
            let _page = in_a_page(&field);
            assert!(typed(&field, text), "else the keys type {text} once more");
            assert_eq!(value(&field), after);
        }
    }

    #[test]
    fn a_text_that_its_app_is_busy_with_is_not_written_again() {
        let field = field("old").writing().busy_after_a_text();
        assert!(typed(&field, "new"));
        assert_eq!(field.done().len(), 1);
        let field = super::tests::field("old").writing().busy_after_a_text();
        let selection = select(&field).unwrap();
        assert_eq!(replace(selection, &field, "new"), Ok(true));
        assert!(field.reads() < LOOKS, "each look can take a second then");
        let whole = super::tests::field("old").taking(&["AXSelectedTextRange", "AXValue"]);
        let whole = whole.busy_after_a_text();
        let selection = select(&whole).unwrap();
        assert_eq!(replace(selection, &whole, "new"), Err("replacement_unverified"));
        let plain = super::tests::field("old").taking(&["AXValue"]).busy_after_a_text();
        let _page = in_a_page(&plain);
        assert!(typed(&plain, " new"), "nothing else writes there");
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

    fn replace(selection: Selection, field: &Arc<FakeElement>, text: &str) -> Result<bool, &'static str> {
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
            assert_eq!(replace(selection, &field, text), Ok(true));
            assert_eq!(value(&field), text);
        }
        let whole = super::tests::field("old").taking(&["AXSelectedTextRange", "AXValue"]);
        let selection = select(&whole).unwrap();
        assert_eq!(replace(selection, &whole, "new"), Ok(true));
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
