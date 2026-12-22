//! What is around an element and says what it is for: the dialog it sits in,
//! what opened over the app, a name to go by. An "OK" under "Delete “Report
//! 12”? This cannot be undone." deletes, and the brain asks first.

use std::collections::HashSet;

use freefall_system::{Attribute, Desk, Facts, Handle};

const DIALOG: usize = 200;
/// Of a name, a help text and a value.
pub(super) const NAME: usize = 120;
/// Elements of a dialog that are looked at for its text.
const PARTS: usize = 80;
/// How far up the dialog around an element is looked for.
const PARENTS: usize = 32;
/// The windows of these call themselves dialogs and ask nothing: they hold
/// switches, the names of networks and devices, and what was notified. None of
/// that is about the button next to it.
const PANELS: [&str; 3] = [
    "com.apple.controlcenter",
    "com.apple.notificationcenterui",
    "com.apple.MenuBarAgent",
];
/// Each notification asks for itself: "Delete" in one is about that one.
const NOTIFICATION: &str = "AXNotificationCenter";

/// What opens over an app for a moment, in the words of the wire. The user
/// looks at it, and what is behind it is often covered.
pub(super) fn layer_of(facts: &Facts) -> Option<&'static str> {
    match (facts.role.as_str(), facts.subrole.as_str()) {
        ("AXMenu", _) => Some("menu"),
        ("AXPopover", _) => Some("popover"),
        ("AXSheet", _) => Some("sheet"),
        ("AXDialog", _) => Some("dialog"),
        (_, "AXDialog" | "AXSystemDialog" | "AXApplicationDialog" | "AXApplicationAlertDialog") => Some("dialog"),
        (_, subrole) if subrole.starts_with(NOTIFICATION) => Some("dialog"),
        _ => None,
    }
}

/// Its title and texts are about every button in it. Not so a group with a
/// title: one called "Notifications for sent mail" says nothing of its switches.
pub(super) fn is_dialog(facts: &Facts) -> bool {
    matches!(layer_of(facts), Some("sheet" | "dialog"))
}

/// What a container calls itself.
pub(super) fn own_name(facts: &Facts) -> &str {
    match facts.title.is_empty() {
        true => &facts.label,
        false => &facts.title,
    }
}

/// What an element is called: the first of these that says something.
pub(super) fn name(facts: &Facts) -> &str {
    let names = [&facts.title, &facts.label, &facts.placeholder, &facts.help];
    let name = names.into_iter().find(|name| !name.trim().is_empty());
    name.map(|name| cut(name, NAME)).unwrap_or_default()
}

/// At most so many characters.
pub(super) fn cut(text: &str, most: usize) -> &str {
    text.char_indices().nth(most).map_or(text, |(end, _)| &text[..end])
}

/// The title of a dialog and the texts in it.
pub(super) fn dialog_text(dialog: &Handle, facts: &Facts) -> String {
    let mut texts = vec![own_name(facts).to_string()];
    let mut left = vec![dialog.clone()];
    // One more for the dialog itself.
    for _ in 0..=PARTS {
        let Some(element) = left.pop() else { break };
        let Some((facts, children)) = element.facts_and("AXChildren") else {
            continue;
        };
        if facts.is_secret() {
            continue;
        }
        if facts.role == "AXStaticText" {
            texts.extend(element.value());
        }
        let children = children.and_then(Attribute::elements).unwrap_or_default();
        left.extend(children.into_iter().rev());
    }
    one_line(&texts)
}

fn one_line(texts: &[String]) -> String {
    let mut seen = HashSet::new();
    let texts = texts
        .iter()
        .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "));
    let texts: Vec<_> = texts
        .filter(|text| !text.is_empty() && seen.insert(text.clone()))
        .collect();
    cut(&texts.join(" "), DIALOG).to_string()
}

/// The windows of that app are no questions, whatever they say of themselves.
pub(super) fn is_panel(desk: &dyn Desk, app: i32) -> bool {
    let app = desk.apps().into_iter().find(|running| running.pid == app);
    let bundle = app.and_then(|app| app.bundle);
    bundle.is_some_and(|bundle| PANELS.contains(&&*bundle))
}

/// Of the nearest dialog around it, for what is looked at before the window
/// it sits in: a popover in "Delete account?". `in_panel`: the window is none.
pub(super) fn dialog_around(element: &Handle, in_panel: bool) -> String {
    for (around, facts) in element.clone().outwards().skip(1).take(PARENTS) {
        let is_end = matches!(facts.role.as_str(), "AXWindow" | "AXApplication");
        if is_dialog(&facts) && !(is_end && in_panel) {
            return dialog_text(&around, &facts);
        }
        if is_end {
            break;
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use std::slice;
    use std::sync::Arc;

    use freefall_system::testing::{FakeDesk, FakeElement};

    use super::*;

    fn facts(role: &str, subrole: &str) -> Facts {
        Facts {
            role: role.into(),
            subrole: subrole.into(),
            ..Facts::default()
        }
    }

    #[test]
    fn what_opens_over_an_app_has_a_layer() {
        for (role, subrole, layer) in [
            ("AXMenu", "", Some("menu")),
            ("AXPopover", "", Some("popover")),
            ("AXSheet", "", Some("sheet")),
            ("AXDialog", "", Some("dialog")),
            ("AXWindow", "AXDialog", Some("dialog")),
            ("AXWindow", "AXSystemDialog", Some("dialog")),
            ("AXGroup", "AXApplicationDialog", Some("dialog")),
            ("AXGroup", "AXApplicationAlertDialog", Some("dialog")),
            ("AXGroup", "AXNotificationCenterBannerStack", Some("dialog")),
            ("AXWindow", "AXStandardWindow", None),
            ("AXMenuBar", "", None),
            ("AXGroup", "", None),
        ] {
            let facts = facts(role, subrole);
            assert_eq!(layer_of(&facts), layer, "{role} {subrole}");
            assert_eq!(is_dialog(&facts), matches!(layer, Some("sheet" | "dialog")));
        }
    }

    #[test]
    fn a_group_with_a_title_is_no_dialog() {
        let group = Facts {
            title: "Delete account".into(),
            ..facts("AXGroup", "")
        };
        assert!(!is_dialog(&group));
    }

    #[test]
    fn a_name_is_the_first_that_says_something() {
        let named = |title: &str, label: &str, placeholder: &str, help: &str| {
            let facts = Facts {
                title: title.into(),
                label: label.into(),
                placeholder: placeholder.into(),
                help: help.into(),
                ..Facts::default()
            };
            name(&facts).to_string()
        };
        assert_eq!(named("Send", "x", "", "y"), "Send");
        assert_eq!(named(" ", "", "", "Move to Trash"), "Move to Trash");
        assert_eq!(named(" ", "", "", ""), "");
        assert_eq!(named(&"é".repeat(500), "", "", "").chars().count(), 120);
    }

    #[test]
    fn a_dialog_is_told_on_one_short_line() {
        let line = |texts: &[&str]| one_line(&texts.iter().map(|text| text.to_string()).collect::<Vec<_>>());
        let texts = [
            "",
            "Delete “Report 12”?",
            "This  cannot\nbe undone.",
            "Delete “Report 12”?",
        ];
        assert_eq!(line(&texts), "Delete “Report 12”? This cannot be undone.");
        assert_eq!(line(&["Warning", &"x".repeat(500)]).chars().count(), DIALOG);
    }

    fn text(says: &str) -> Arc<FakeElement> {
        FakeElement::new("AXStaticText").holding(says)
    }

    fn window(subrole: &str, title: &str, children: &[Arc<FakeElement>]) -> Arc<FakeElement> {
        let subrole = Attribute::Text(subrole.into());
        let window = FakeElement::new("AXWindow").with("AXSubrole", subrole);
        window.titled(title).around(children)
    }

    fn around(element: Arc<FakeElement>) -> String {
        dialog_around(&(element as Handle), false)
    }

    #[test]
    fn a_popover_in_a_dialog_keeps_the_text_of_the_dialog() {
        let popover = FakeElement::new("AXPopover");
        let password = FakeElement::new("AXSecureTextField")
            .holding("hunter2")
            .around(&[text("hunter2")]);
        let typed = FakeElement::new("AXTextField").holding("my name");
        let group = FakeElement::new("AXGroup").around(&[typed, popover.clone()]);
        let _dialog = window(
            "AXDialog",
            "Delete account?",
            &[text("This cannot be undone."), password.clone(), group],
        );
        assert_eq!(around(popover), "Delete account? This cannot be undone.");
        assert_eq!(password.reads(), 1, "what it is, and not what is in it");
    }

    #[test]
    fn a_plain_window_and_a_menu_of_the_app_are_no_dialog() {
        let popover = FakeElement::new("AXPopover");
        let texts = text("Delete account? This cannot be undone.");
        let plain = window("AXStandardWindow", "Inbox", &[texts, popover.clone()]);
        let _dialog = window("AXDialog", "Preferences", &[plain]);
        assert_eq!(around(popover), "", "a window is where it ends");
        let menu = FakeElement::new("AXMenu");
        let bar = FakeElement::new("AXMenuBar").around(slice::from_ref(&menu));
        let _app = FakeElement::new("AXApplication").around(&[bar]);
        assert_eq!(around(menu), "");
    }

    #[test]
    fn the_nearest_dialog_counts() {
        let menu = FakeElement::new("AXMenu");
        let sheet = FakeElement::new("AXSheet")
            .titled("Erase disk?")
            .around(&[text("All data will be lost."), menu.clone()]);
        let _window = window("AXDialog", "Preferences", &[sheet]);
        assert_eq!(around(menu), "Erase disk? All data will be lost.");
    }

    #[test]
    fn a_panel_of_the_system_asks_nothing_and_a_notification_in_it_does() {
        let desk = FakeDesk::new();
        desk.open_app(10, "Centro de control", "com.apple.controlcenter");
        desk.open_app(11, "Installer", "com.apple.installer");
        assert!(is_panel(&desk, 10) && !is_panel(&desk, 11) && !is_panel(&desk, 12));

        let (switch, clear) = (FakeElement::new("AXCheckBox"), FakeElement::new("AXButton"));
        let banner = FakeElement::new("AXGroup")
            .with("AXSubrole", Attribute::Text("AXNotificationCenterBanner".into()))
            .with("AXDescription", Attribute::Text("Disk Utility, Erase the disk?".into()))
            .around(slice::from_ref(&clear));
        let song = text("Delete it all");
        let _panel = window("AXSystemDialog", "", &[song.clone(), switch.clone(), banner]);
        let around = |element: Arc<FakeElement>| dialog_around(&(element as Handle), true);
        assert_eq!(around(switch), "");
        assert_eq!(song.reads(), 0, "nobody looks for a question");
        assert_eq!(around(clear), "Disk Utility, Erase the disk?");
    }

    #[test]
    fn a_long_dialog_is_not_read_to_its_end() {
        let texts: Vec<_> = (0..200).map(|_| text("")).collect();
        let _dialog = FakeElement::new("AXSheet").around(&texts);
        around(texts[199].clone());
        let read = texts.iter().filter(|text| text.reads() > 0).count();
        assert_eq!(read, PARTS + 1, "the ones there is room for, and the one it asks for");
    }
}
