//! What accessibility knows of an app: a tree of elements, each with named
//! attributes and actions. The names are Apple's (`AXRole`, `AXPress`).

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use crate::place::{Point, Rect};

/// An element, or an app as the root of its elements. Every call goes to that
/// app and comes back empty when it does not answer; whoever asks has another
/// way or does without.
pub trait Element: Send + Sync + 'static {
    fn pid(&self) -> i32;
    /// Attributes in one go, in the order of `names`. `None`: it has no such
    /// attribute, or the element is gone.
    fn read(&self, names: &[&str]) -> Vec<Option<Attribute>>;
    fn can_set(&self, name: &str) -> bool;
    /// Whether the app took it, which does not say that it shows.
    fn set(&self, name: &str, value: Attribute) -> bool;
    fn actions(&self) -> Vec<String>;
    fn perform(&self, action: &str) -> bool;
    /// The element the app says is at that place.
    fn at(&self, point: Point) -> Option<Handle>;
    fn is(&self, other: &dyn Element) -> bool;
    fn as_any(&self) -> &dyn Any;
}

pub type Handle = Arc<dyn Element>;

#[derive(Clone)]
pub enum Attribute {
    Text(String),
    Flag(bool),
    Number(f64),
    Point(Point),
    Size(f64, f64),
    /// Of a text, in UTF-16 units: where it starts and how long it is.
    Range(usize, usize),
    Element(Handle),
    Elements(Vec<Handle>),
}

impl Attribute {
    pub fn text(self) -> Option<String> {
        match self {
            Attribute::Text(text) => Some(text),
            Attribute::Number(number) => Some(number.to_string()),
            Attribute::Flag(on) => Some(u8::from(on).to_string()),
            _ => None,
        }
    }

    pub fn flag(self) -> Option<bool> {
        match self {
            Attribute::Flag(on) => Some(on),
            _ => None,
        }
    }

    pub fn range(self) -> Option<(usize, usize)> {
        match self {
            Attribute::Range(start, length) => Some((start, length)),
            _ => None,
        }
    }

    pub fn element(self) -> Option<Handle> {
        match self {
            Attribute::Element(element) => Some(element),
            _ => None,
        }
    }

    pub fn elements(self) -> Option<Vec<Handle>> {
        match self {
            Attribute::Elements(elements) => Some(elements),
            _ => None,
        }
    }
}

impl fmt::Debug for Attribute {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Attribute::Text(text) => write!(f, "{text:?}"),
            Attribute::Flag(on) => write!(f, "{on}"),
            Attribute::Number(number) => write!(f, "{number}"),
            Attribute::Point(place) => write!(f, "{place:?}"),
            Attribute::Size(w, h) => write!(f, "{w} x {h}"),
            Attribute::Range(start, length) => write!(f, "{length} from {start}"),
            Attribute::Element(_) => write!(f, "an element"),
            Attribute::Elements(elements) => write!(f, "{} elements", elements.len()),
        }
    }
}

/// What an element is, without what is written in it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Facts {
    pub role: String,
    pub subrole: String,
    pub title: String,
    /// What a screen reader says of it.
    pub label: String,
    pub placeholder: String,
    pub help: String,
    pub id: String,
    /// `None`: it is nowhere on the screens.
    pub area: Option<Rect>,
    pub enabled: bool,
}

impl Facts {
    /// Of a password: what is in it is never read, nor what is under it.
    pub fn is_secret(&self) -> bool {
        self.role == "AXSecureTextField" || self.subrole == "AXSecureTextField"
    }

    pub fn takes_text(&self) -> bool {
        matches!(
            self.role.as_str(),
            "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox"
        )
    }

    pub fn is_control(&self) -> bool {
        matches!(
            self.role.as_str(),
            "AXButton"
                | "AXCheckBox"
                | "AXRadioButton"
                | "AXMenuItem"
                | "AXMenuButton"
                | "AXPopUpButton"
                | "AXLink"
                | "AXDisclosureTriangle"
                | "AXMenuBarItem"
                | "AXTab"
        )
    }
}

impl dyn Element {
    pub fn get(&self, name: &str) -> Option<Attribute> {
        self.read(&[name]).pop()?
    }

    pub fn text(&self, name: &str) -> Option<String> {
        self.get(name)?.text()
    }

    pub fn element(&self, name: &str) -> Option<Handle> {
        self.get(name)?.element()
    }

    pub fn elements(&self, name: &str) -> Vec<Handle> {
        self.get(name).and_then(Attribute::elements).unwrap_or_default()
    }

    pub fn children(&self) -> Vec<Handle> {
        self.elements("AXChildren")
    }

    pub fn parent(&self) -> Option<Handle> {
        self.element("AXParent")
    }

    /// Of an app: the element its keys go to.
    pub fn focused(&self) -> Option<Handle> {
        self.element("AXFocusedUIElement")
    }

    /// Of an app: every window it tells of. The list alone can be empty, as
    /// when its windows are on another Space.
    pub fn windows(&self) -> Vec<Handle> {
        let mut read = self
            .read(&[
                "AXWindows",
                "AXMainWindow",
                "AXFocusedWindow",
                "AXFocusedUIElement",
                "AXChildren",
            ])
            .into_iter();
        let mut next = || read.next().flatten();
        let mut windows = next().and_then(Attribute::elements).unwrap_or_default();
        let (main, front, focused) = (next(), next(), next().and_then(Attribute::element));
        let children = next().and_then(Attribute::elements).unwrap_or_default();
        let around = focused.as_ref().and_then(|focused| focused.element("AXWindow"));
        let is_window = |element: &Handle| element.text("AXRole").as_deref() == Some("AXWindow");
        let named = [main, front].into_iter().flatten().filter_map(Attribute::element);
        let others = focused.into_iter().chain(children).filter(is_window);
        for window in named.chain(around).chain(others) {
            if windows.iter().all(|known| !known.is(&*window)) {
                windows.push(window);
            }
        }
        windows
    }

    /// `None`: the element is gone.
    pub fn facts(&self) -> Option<Facts> {
        const NAMES: [&str; 10] = [
            "AXRole",
            "AXSubrole",
            "AXTitle",
            "AXDescription",
            "AXPlaceholderValue",
            "AXHelp",
            "AXIdentifier",
            "AXPosition",
            "AXSize",
            "AXEnabled",
        ];
        let mut read = self.read(&NAMES).into_iter();
        let mut next = || read.next().flatten();
        let role = next()?.text()?;
        let mut text = || next().and_then(Attribute::text).unwrap_or_default();
        let (subrole, title, label, placeholder, help, id) = (text(), text(), text(), text(), text(), text());
        let area = match (next(), next()) {
            (Some(Attribute::Point(place)), Some(Attribute::Size(w, h))) => Some(Rect::new(place.x, place.y, w, h)),
            _ => None,
        };
        Some(Facts {
            role,
            subrole,
            title,
            label,
            placeholder,
            help,
            id,
            area,
            enabled: next().and_then(Attribute::flag).unwrap_or(true),
        })
    }

    /// What is written in it. The caller has seen that it is no password.
    pub fn value(&self) -> Option<String> {
        self.text("AXValue")
    }

    pub fn can(&self, action: &str) -> bool {
        self.actions().iter().any(|name| name == action)
    }

    pub fn focus(&self) -> bool {
        self.set("AXFocused", Attribute::Flag(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeElement;

    #[test]
    fn facts_are_read_in_one_go_and_leave_the_text_out() {
        let field = FakeElement::new("AXTextField")
            .titled("Password")
            .with("AXSubrole", Attribute::Text("AXSecureTextField".into()))
            .with("AXValue", Attribute::Text("secret".into()))
            .placed(Rect::new(10.0, 20.0, 200.0, 24.0));
        let handle: Handle = field.clone();
        let facts = handle.facts().unwrap();
        assert!(facts.is_secret() && facts.takes_text() && !facts.is_control());
        assert_eq!(facts.title, "Password");
        assert_eq!(facts.area, Some(Rect::new(10.0, 20.0, 200.0, 24.0)));
        assert!(facts.enabled, "unless it says otherwise");
        assert_eq!(field.reads(), 1);
        assert!(!format!("{facts:?}").contains("secret"));
    }

    #[test]
    fn a_gone_element_has_no_facts() {
        let button = FakeElement::new("AXButton").titled("OK");
        let handle: Handle = button.clone();
        assert!(handle.facts().unwrap().is_control());
        button.forget();
        assert_eq!(handle.facts(), None);
        assert!(!handle.focus());
        assert!(handle.children().is_empty());
    }

    #[test]
    fn an_app_has_each_window_once_wherever_it_tells_of_it() {
        let window = |title: &str| FakeElement::new("AXWindow").titled(title);
        let (listed, main, focused, child) = (window("listed"), window("main"), window("focused"), window("child"));
        let button = FakeElement::new("AXButton").with("AXWindow", Attribute::Element(listed.clone()));
        let app = FakeElement::new("AXApplication")
            .with("AXWindows", Attribute::Elements(vec![listed.clone()]))
            .with("AXMainWindow", Attribute::Element(main))
            .with("AXFocusedWindow", Attribute::Element(focused))
            .with("AXFocusedUIElement", Attribute::Element(button))
            .around(&[child, listed, FakeElement::new("AXMenuBar")]);
        let app: Handle = app;
        let titles: Vec<_> = app
            .windows()
            .iter()
            .filter_map(|window| window.text("AXTitle"))
            .collect();
        assert_eq!(titles, ["listed", "main", "focused", "child"]);
        let bare: Handle = FakeElement::new("AXApplication");
        assert!(bare.windows().is_empty());
    }

    #[test]
    fn numbers_and_switches_read_as_text() {
        let number = Attribute::Number(3.0).text();
        assert_eq!(number.as_deref(), Some("3"));
        assert_eq!(Attribute::Number(0.25).text().as_deref(), Some("0.25"));
        assert_eq!(Attribute::Flag(true).text().as_deref(), Some("1"));
        assert_eq!(Attribute::Range(1, 2).text(), None);
    }
}
