//! The windows of an app and the tabs in them, by their names.

use std::collections::VecDeque;
use std::time::Instant;

use freefall_lines::clean;
use freefall_system::{Attribute, Handle};

const BAR: &str = "AXTabGroup";

/// What a bar with tabs can be in. A page and a list are not among them: they
/// can have thousands of elements.
const HOLDERS: [&str; 3] = ["AXGroup", "AXSplitGroup", "AXToolbar"];

/// The most elements of a window to look at before its tabs. Chrome has them
/// behind about fifty.
const MOST: usize = 150;

pub struct AppWindow {
    pub window: Handle,
    pub name: String,
    pub tabs: Vec<Tab>,
}

pub struct Tab {
    pub button: Handle,
    /// Empty: it has none to go by, and still counts as one.
    pub name: String,
    /// `None`: the app does not say.
    pub is_on: Option<bool>,
}

/// The front window first, as far as the app tells until then.
pub fn windows_of(app: &Handle, until: Instant) -> Vec<AppWindow> {
    let windows = app.windows().into_iter();
    let windows = windows.take_while(|_| Instant::now() < until).map(|window| AppWindow {
        name: name(window.text("AXTitle")).unwrap_or_default(),
        window,
        tabs: Vec::new(),
    });
    // All names first: the tabs of many windows take their time.
    let mut windows: Vec<AppWindow> = windows.collect();
    for window in &mut windows {
        window.tabs = tabs_in(&window.window, until);
    }
    windows
}

/// The window of an app that has the keys, or would have them if it were in
/// front.
pub fn shown_by(app: &Handle) -> Option<Handle> {
    app.element("AXFocusedWindow").or_else(|| app.element("AXMainWindow"))
}

/// Of the first bar in a window that has some.
pub fn tabs_in(window: &Handle, until: Instant) -> Vec<Tab> {
    let mut left = VecDeque::from([(window.clone(), false)]);
    let mut others = 0;
    while let Some((holder, is_bar)) = left.pop_front() {
        let mut tabs = Vec::new();
        for element in holder.children() {
            if others == MOST || Instant::now() >= until {
                return tabs;
            }
            // Only these two of whatever is there: it can be a password field.
            let mut read = element.read(&["AXRole", "AXSubrole"]).into_iter();
            let mut text = || read.next().flatten().and_then(Attribute::text).unwrap_or_default();
            let (role, subrole) = (text(), text());
            if role == "AXRadioButton" && (is_bar || subrole == "AXTabButton") {
                tabs.push(Tab::of(element));
                continue;
            }
            others += 1;
            match &*role {
                BAR => left.push_front((element, true)),
                role if HOLDERS.contains(&role) => left.push_back((element, false)),
                _ => {}
            }
        }
        if !tabs.is_empty() {
            return tabs;
        }
    }
    Vec::new()
}

impl Tab {
    fn of(button: Handle) -> Tab {
        let mut read = button.read(&["AXTitle", "AXDescription", "AXValue"]).into_iter();
        let mut next = || read.next().flatten();
        let (title, label) = (next().and_then(Attribute::text), next().and_then(Attribute::text));
        let is_on = match next() {
            Some(Attribute::Flag(on)) => Some(on),
            Some(Attribute::Number(on)) => Some(on != 0.0),
            _ => None,
        };
        Tab {
            name: name(title).or_else(|| name(label)).unwrap_or_default(),
            button,
            is_on,
        }
    }
}

fn name(text: Option<String>) -> Option<String> {
    text.map(|text| clean(&text)).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use freefall_system::testing::FakeElement;

    use super::*;

    fn text(text: &str) -> Attribute {
        Attribute::Text(text.into())
    }

    fn around(role: &str, children: &[Arc<FakeElement>]) -> Arc<FakeElement> {
        FakeElement::new(role).around(children)
    }

    fn tab(name: &str, is_on: bool) -> Arc<FakeElement> {
        let tab = FakeElement::new("AXRadioButton").titled(name);
        tab.with("AXSubrole", text("AXTabButton"))
            .with("AXValue", Attribute::Flag(is_on))
    }

    fn told(window: Arc<FakeElement>) -> Vec<(String, Option<bool>)> {
        let window: Handle = window;
        let tabs = tabs_in(&window, Instant::now() + Duration::from_secs(60)).into_iter();
        tabs.map(|tab| (tab.name, tab.is_on)).collect()
    }

    #[test]
    fn the_tabs_of_a_terminal_are_beside_its_text() {
        let screen = around("AXScrollArea", &[FakeElement::new("AXTextArea").holding("secret")]);
        let bar = [
            tab("✳ audio", false),
            tab("invoices", true),
            FakeElement::new("AXButton").titled("New Tab"),
        ];
        let window = around("AXWindow", &[around("AXSplitGroup", &[screen]), around(BAR, &bar)]);
        assert_eq!(
            told(window),
            [("✳ audio".into(), Some(false)), ("invoices".into(), Some(true))]
        );
    }

    /// Their name is only in what a screen reader says of them.
    #[test]
    fn the_tabs_of_a_browser_are_deep_down_and_no_page_is_walked() {
        let link = FakeElement::new("AXRadioButton").titled("In the page");
        let page = around("AXWebArea", &[around(BAR, std::slice::from_ref(&link))]);
        let named = tab("", true).with("AXDescription", text("Inbox\u{200b} (3)\n"));
        let bar = (0..5).fold(around(BAR, &[named]), |inner, _| around("AXGroup", &[inner]));
        let window = around("AXWindow", &[around("AXGroup", &[page]), bar]);
        assert_eq!(told(window), [("Inbox (3)".into(), Some(true))]);
        assert_eq!(link.reads(), 0);
    }

    #[test]
    fn what_a_bar_has_are_tabs_also_without_a_name_and_other_choices_are_none() {
        let choice = |name: &str| FakeElement::new("AXRadioButton").titled(name);
        let numbered = choice("audio").with("AXValue", Attribute::Number(1.0));
        let bar = around(BAR, &[numbered, choice("invoices"), choice(" ")]);
        assert_eq!(
            told(around("AXWindow", &[around("AXGroup", &[choice("Yes")]), bar])),
            [
                ("audio".into(), Some(true)),
                ("invoices".into(), None),
                (String::new(), None)
            ]
        );
        assert_eq!(told(around("AXWindow", &[around("AXGroup", &[choice("Yes")])])), []);
    }

    #[test]
    fn it_gives_up_on_a_window_with_too_much_in_it_and_when_the_time_is_over() {
        let many: Vec<_> = (0..MOST + 1).map(|_| FakeElement::new("AXGroup")).collect();
        let window = around(
            "AXWindow",
            &[around("AXGroup", &many), around(BAR, &[tab("audio", true)])],
        );
        assert_eq!(
            told(window),
            [("audio".into(), Some(true))],
            "a bar comes before what is beside it"
        );
        let bar = around("AXGroup", &[around("AXGroup", &[around(BAR, &[tab("audio", true)])])]);
        let window = around("AXWindow", &[around("AXGroup", &many), bar]);
        assert_eq!(told(window), []);
        assert_eq!(many.last().unwrap().reads(), 0);

        let bar = around(BAR, &[tab("audio", true)]);
        let window: Handle = around("AXWindow", std::slice::from_ref(&bar));
        assert!(tabs_in(&window, Instant::now()).is_empty());
        assert_eq!(bar.reads(), 0);
    }

    #[test]
    fn a_window_has_its_name_and_its_tabs() {
        let plain = FakeElement::new("AXWindow").titled("Groceries");
        let tabbed = around("AXWindow", &[around(BAR, &[tab("audio", true)])]).titled("audio — 120×40");
        let app: Handle = around("AXApplication", &[plain, tabbed]);
        let windows = windows_of(&app, Instant::now() + Duration::from_secs(60)).into_iter();
        let told: Vec<_> = windows.map(|window| (window.name, window.tabs.len())).collect();
        assert_eq!(told, [("Groceries".into(), 0), ("audio — 120×40".into(), 1)]);
    }
}
