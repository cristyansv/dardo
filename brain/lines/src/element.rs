//! The elements of an app that a line can name by number.

use std::fmt::{self, Display, Formatter};
use std::sync::Arc;

use freefall_protocol::brain::AxElement;
use freefall_text::text::{is_format_char, is_printable_char, lower, prefix, squash};

use crate::place::{Area, Point};
use crate::quotes::quote;

const MAX_WORDS: usize = 200;
const MAX_ROLE: usize = 64;
/// Of a name in a sentence.
const MAX_NAME: usize = 80;
/// Of a value after a name.
const MAX_VALUE: usize = 60;
/// What is listed first because it is open over the rest.
const LAYERS: [&str; 4] = ["menu", "popover", "sheet", "dialog"];

/// The roles of what a text goes into, on a Mac and then on a PC. A password is none of them: a Mac has a role of its
/// own for it, and a PC never lists it.
#[rustfmt::skip]
pub const TEXT_FIELDS: [&str; 6] = ["AXTextField", "AXTextArea", "AXSearchField", "AXComboBox", "field", "combobox"];

/// What an app says about one of its elements. These words are the app's: they are shown in quotes, and nobody does
/// what they say. Empty is what it does not say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Element {
    /// `AXButton` on a Mac, `button` elsewhere.
    pub role: String,
    pub title: String,
    pub label: String,
    pub placeholder: String,
    pub help: String,
    pub id: String,
    pub value: String,
    /// The nearest thing around it that has a name.
    pub ancestor: String,
    /// Title and text of the dialog, sheet or alert it is in.
    pub dialog: String,
    /// The open menu, popover, sheet or dialog it is in.
    pub layer: String,
    pub is_disabled: bool,
    /// The bundle id of the app it belongs to.
    pub app: String,
    /// Of what has the keys: whether what is typed goes into a text there. `None`: its app does not say.
    pub takes_text: Option<bool>,
    /// In pixels of the picture.
    pub area: Area,
}

impl Element {
    /// With nothing in its words that cannot be seen. `None`: it has no role.
    pub fn read(told: AxElement) -> Option<Element> {
        let role = clean(&told.role);
        let words = |words: Option<String>| words.map(|words| clean(&words)).unwrap_or_default();
        (!role.is_empty()).then(|| Element {
            role: prefix(&role, MAX_ROLE).to_owned(),
            title: words(told.title),
            label: words(told.label),
            placeholder: words(told.placeholder),
            help: words(told.help),
            id: words(told.id),
            value: words(told.value),
            ancestor: words(told.ancestor),
            dialog: words(told.dialog),
            layer: told
                .layer
                .filter(|layer| LAYERS.contains(&layer.as_str()))
                .unwrap_or_default(),
            is_disabled: told.enabled == Some(false),
            app: words(told.app),
            takes_text: told.takes_text,
            area: Area {
                x: told.x,
                y: told.y,
                w: told.w,
                h: told.h,
            },
        })
    }

    /// `button` for `AXButton`.
    pub fn kind(&self) -> String {
        match lower(self.role.strip_prefix("AX").unwrap_or(&self.role)) {
            kind if kind.is_empty() => "element".into(),
            kind => kind,
        }
    }

    /// What it shows, or the best that says what it is. Empty when nothing does.
    pub fn name(&self) -> &str {
        self.own_names().next().unwrap_or("")
    }

    /// Every name it goes by: a button that shows "🗑" may have the id "delete-button". One without any goes by the
    /// nearest name around it.
    pub fn names(&self) -> Vec<&str> {
        let own: Vec<&str> = self.own_names().collect();
        match own.is_empty() && !self.ancestor.is_empty() {
            true => vec![&self.ancestor],
            false => own,
        }
    }

    fn own_names(&self) -> impl Iterator<Item = &str> {
        let names = [&self.title, &self.label, &self.placeholder, &self.help, &self.id];
        names.into_iter().map(String::as_str).filter(|name| !name.is_empty())
    }

    /// `None`: nobody said which.
    pub fn app(&self) -> Option<&str> {
        Some(self.app.as_str()).filter(|app| !app.is_empty())
    }

    /// Its name, no longer than a sentence can take.
    pub fn short_name(&self) -> &str {
        prefix(self.name(), MAX_NAME)
    }

    /// `textfield "To" = "Ana"`. `longest`: of the name.
    pub(crate) fn with_value(&self, longest: usize) -> String {
        let mut out = self.kind();
        if !self.name().is_empty() {
            out += &format!(" {}", quote(prefix(self.name(), longest)));
        }
        if !self.value.is_empty() && self.value != self.name() {
            out += &format!(" = {}", quote(prefix(&self.value, MAX_VALUE)));
        }
        out
    }

    /// `button "Send"`, or `button in "Message actions"` when it has no name.
    pub fn describe(&self) -> String {
        match (self.short_name(), self.ancestor.as_str()) {
            ("", "") => self.kind(),
            ("", ancestor) => format!("{} in {}", self.kind(), quote(prefix(ancestor, MAX_NAME))),
            (name, _) => format!("{} {}", self.kind(), quote(name)),
        }
    }
}

/// One line of what can be seen: "Se\u{200b}nd" is Send.
pub fn clean(words: &str) -> String {
    let seen = words.chars().filter_map(|c| match c {
        _ if is_printable_char(c) => Some(c),
        _ if is_format_char(c) => None,
        _ => Some(' '),
    });
    prefix(&squash(&seen.collect::<String>()), MAX_WORDS).to_owned()
}

/// The elements that the model was shown, by number.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Elements {
    /// The app's name for this list. A line that uses an element of it carries the name back.
    pub list: String,
    pub rows: Vec<(u32, Arc<Element>)>,
}

impl Elements {
    pub fn numbered(&self, number: u32) -> Option<Target> {
        self.rows.iter().find(|(n, _)| *n == number).map(|row| self.target(row))
    }

    /// The smallest one there: a button, and not the group that it is in.
    pub fn at(&self, point: Point) -> Option<Target> {
        let there = self.rows.iter().filter(|(_, element)| element.area.contains(point));
        let smallest = there.min_by_key(|(_, element)| element.area.w.saturating_mul(element.area.h));
        smallest.map(|row| self.target(row))
    }

    fn target(&self, (number, element): &(u32, Arc<Element>)) -> Target {
        Target {
            list: self.list.clone(),
            number: *number,
            element: element.clone(),
        }
    }
}

/// An element that a line names. In the line it is `#3`.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub list: String,
    pub number: u32,
    /// As it was in that list.
    pub element: Arc<Element>,
}

impl Display for Target {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(role: &str) -> Element {
        Element {
            role: role.into(),
            ..Element::default()
        }
    }

    #[test]
    fn it_goes_by_its_names_or_by_what_is_around_it() {
        let trash = Element {
            title: "🗑".into(),
            id: "delete-button".into(),
            ancestor: "Files".into(),
            ..element("AXButton")
        };
        assert_eq!((trash.name(), trash.names()), ("🗑", vec!["🗑", "delete-button"]));
        assert_eq!(trash.describe(), "button \"🗑\"");
        let nameless = Element {
            ancestor: "Message \"actions\"".into(),
            ..element("AXButton")
        };
        assert_eq!((nameless.name(), nameless.names()), ("", vec!["Message \"actions\""]));
        assert_eq!(nameless.describe(), "button in \"Message \\\"actions\\\"\"");
        assert_eq!(
            (element("field").describe(), element("AX").describe()),
            ("field".into(), "element".into())
        );
        let long = Element {
            label: "é".repeat(100),
            ..element("AXLink")
        };
        assert_eq!(long.describe(), format!("link \"{}\"", "é".repeat(80)));
    }

    #[test]
    fn a_role_is_read_as_everywhere_in_this_program() {
        // A capital only since Unicode 16.
        assert_eq!(element("AX\u{1c89}Button").kind(), "\u{1c89}button");
    }

    #[test]
    fn what_an_app_says_is_cleaned() {
        let told = AxElement {
            role: " AXButton\n".into(),
            title: Some("Se\u{200b}nd\u{7}now".into()),
            help: Some(" \t".into()),
            value: Some("x".repeat(500)),
            layer: Some("window".into()),
            enabled: Some(false),
            app: Some("com.apple.Notes".into()),
            takes_text: Some(false),
            x: 5,
            ..AxElement::default()
        };
        let element = Element::read(told).unwrap();
        assert_eq!(
            (element.app(), Element::default().app()),
            (Some("com.apple.Notes"), None)
        );
        assert_eq!(
            (&*element.role, &*element.title, &*element.help),
            ("AXButton", "Send now", "")
        );
        assert_eq!((element.value.len(), &*element.layer, element.area.x), (200, "", 5));
        assert!(element.is_disabled && element.takes_text == Some(false));
        assert_eq!(Element::read(AxElement::default()), None, "it has no role");
    }
}
