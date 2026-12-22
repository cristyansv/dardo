//! The icons on the right side of the menu bar: "Wi-Fi", "Control Center",
//! those of other apps. They are there whatever the user works in.

use std::collections::BTreeSet;
use std::thread;

use freefall_protocol::brain::AxElement;
use freefall_system::{App, Attribute, Desk, Facts, Handle, Mapping, Rect, Window};

use super::context::{NAME, cut, own_name};
use super::walk::place;

/// On macOS 27 it shows the icons of all apps in a window of its own.
const HOST: &str = "com.apple.MenuBarAgent";
pub(super) const ROLE: &str = "AXMenuBarItem";
/// More than any app has parts there.
const PARTS: usize = 200;

/// From left to right, and none of Freefall, which would ask itself.
pub(super) fn icons(desk: &dyn Desk, windows: &[Window], own: i32, picture: Mapping) -> Vec<AxElement> {
    let is_here = |window: &&Window| window.is_menu_bar() && window.area.common(picture.area).is_some();
    let Some(bar) = windows.iter().find(is_here) else {
        return vec![];
    };
    let apps = desk.apps();
    let mut owners = owners(desk, windows, bar.area, &apps);
    owners.remove(&own);
    // Twenty apps one after another take longer than the one in front.
    let found: Vec<_> = thread::scope(|threads| {
        let ask = |owner: i32| threads.spawn(move || (owner, facts_of(&desk.glance(owner))));
        let asked: Vec<_> = owners.into_iter().map(ask).collect();
        asked.into_iter().filter_map(|asked| asked.join().ok()).collect()
    });
    let described = found.iter().flat_map(|(owner, icons)| {
        let icons = icons.iter();
        icons.filter_map(|facts| describe(facts, || name_of(&apps, *owner), picture))
    });
    let mut icons: Vec<_> = described.collect();
    icons.sort_by_key(|icon| icon.x);
    icons
}

/// Of the windows there, and of what the one window of all icons shows.
fn owners(desk: &dyn Desk, windows: &[Window], bar: Rect, apps: &[App]) -> BTreeSet<i32> {
    let icons = windows
        .iter()
        .filter(|window| window.is_icon() && bar.common(window.area).is_some());
    let mut owners: BTreeSet<_> = icons.map(|window| window.pid).collect();
    if let Some(host) = apps.iter().find(|app| app.bundle.as_deref() == Some(HOST)) {
        // It has the same window once for each screen or Space.
        let shown = desk.glance(host.pid).elements("AXWindows").into_iter().take(1);
        let parts = shown
            .flat_map(|shown| shown.children())
            .flat_map(|part| part.children());
        owners.extend(parts.map(|part| part.pid()).chain([host.pid]));
    }
    owners
}

/// Of the icons of an app. Some are in a group.
fn facts_of(app: &Handle) -> Vec<Facts> {
    let mut left: Vec<Handle> = app.element("AXExtrasMenuBar").into_iter().collect();
    let mut icons = Vec::new();
    for _ in 0..PARTS {
        let Some(part) = left.pop() else { break };
        match part.facts_and("AXChildren") {
            // What it opens is under it.
            Some((facts, _)) if facts.role == ROLE => icons.push(facts),
            Some((_, children)) => left.extend(children.and_then(Attribute::elements).unwrap_or_default()),
            None => {}
        }
    }
    icons
}

/// One name, or "Search" would be Spotlight where a search field is meant.
/// Without one it goes by its app. What it shows, such as the time, is no name.
pub(super) fn describe(
    facts: &Facts,
    name_of_app: impl FnOnce() -> Option<String>,
    picture: Mapping,
) -> Option<AxElement> {
    let [x, y, w, h] = place(facts.area?, picture)?;
    let name = match own_name(facts) {
        "" => name_of_app()?,
        name => cut(name, NAME).to_string(),
    };
    // Of "com.apple.menuextra.wifi" only the end is about this one.
    let id = facts.id.rsplit('.').next().filter(|id| !id.is_empty());
    Some(AxElement {
        role: ROLE.into(),
        title: Some(name),
        id: id.map(str::to_string),
        x,
        y,
        w,
        h,
        ..AxElement::default()
    })
}

pub(super) fn name_of(apps: &[App], pid: i32) -> Option<String> {
    apps.iter().find(|app| app.pid == pid).map(|app| app.name.clone())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_system::Display;
    use freefall_system::testing::{FakeDesk, FakeElement};

    use super::*;

    const OWN: i32 = 9;
    const AGENT: i32 = 20;
    const CHAT: i32 = 21;
    const BAR: Rect = Rect::new(0.0, 0.0, 1440.0, 24.0);
    /// 1440 x 900 points in 720 x 450 pixels.
    const DISPLAY: Display = Display {
        id: 1,
        area: Rect::new(0.0, 0.0, 1440.0, 900.0),
        scale: 1.0,
    };

    fn icon(x: f64) -> Arc<FakeElement> {
        FakeElement::new(ROLE).placed(Rect::new(x, 0.0, 30.0, 24.0))
    }

    fn with(element: Arc<FakeElement>, name: &str, value: &str) -> Arc<FakeElement> {
        element.with(name, Attribute::Text(value.into()))
    }

    fn app(pid: i32, icons: &[Arc<FakeElement>]) -> Arc<FakeElement> {
        let bar = FakeElement::new("AXMenuBar").of(pid).around(icons);
        FakeElement::new("AXApplication")
            .of(pid)
            .with("AXExtrasMenuBar", Attribute::Element(bar))
    }

    fn found(desk: &FakeDesk) -> Vec<(String, i64)> {
        let icons = icons(desk, &desk.windows(), OWN, DISPLAY.picture_of(DISPLAY.area, 720));
        icons.into_iter().map(|icon| (icon.title.unwrap(), icon.x)).collect()
    }

    fn named(icons: &[(&str, i64)]) -> Vec<(String, i64)> {
        icons.iter().map(|(name, x)| (name.to_string(), *x)).collect()
    }

    /// One app shows the clock and the icons of the others.
    fn desk() -> FakeDesk {
        let desk = FakeDesk::new();
        desk.open_app(AGENT, "MenuBarAgent", HOST);
        desk.open_app(CHAT, "Chat", "org.example.chat");
        desk.show_menu_bar(1, BAR);
        let wifi = with(icon(1300.0), "AXDescription", "Wi‑Fi, connected, 3 bars");
        let clock = with(icon(1400.0), "AXDescription", "Clock").holding("Tue Dec 22 12:40");
        let group = FakeElement::new("AXGroup").around(&[wifi, clock]);
        let part = |inside| FakeElement::new("AXGroup").around(&[inside]);
        let of_chat = FakeElement::new("AXApplication").of(CHAT);
        let of_nobody = FakeElement::new("AXGroup").of(AGENT);
        let shown = FakeElement::new("AXWindow").around(&[part(of_nobody), part(of_chat)]);
        let agent = app(AGENT, &[group]).with("AXWindows", Attribute::Elements(vec![shown]));
        desk.describe(AGENT, agent);
        desk.describe(CHAT, app(CHAT, &[icon(1200.0)]));
        desk
    }

    #[test]
    fn the_icons_of_all_apps_are_found_and_one_without_a_name_goes_by_its_app() {
        let expected = [("Chat", 600), ("Wi‑Fi, connected, 3 bars", 650), ("Clock", 700)];
        assert_eq!(found(&desk()), named(&expected));
    }

    #[test]
    fn an_icon_has_one_name_and_the_end_of_its_id() {
        let described = |icon: Arc<FakeElement>| {
            let facts = (icon as Handle).facts().unwrap();
            describe(&facts, || None, DISPLAY.picture_of(DISPLAY.area, 720)).unwrap()
        };
        let search = with(icon(1000.0).titled("Spotlight"), "AXDescription", "Search");
        let expected = AxElement {
            role: ROLE.into(),
            title: Some("Spotlight".into()),
            x: 500,
            w: 15,
            h: 12,
            ..AxElement::default()
        };
        assert_eq!(described(search), expected);
        let sound = with(icon(1000.0), "AXDescription", "Sound").holding("60 %");
        let sound = described(with(sound, "AXIdentifier", "com.apple.menuextra.sound"));
        assert_eq!(
            (sound.title.as_deref(), sound.id.as_deref()),
            (Some("Sound"), Some("sound"))
        );
        assert_eq!(sound.value, None, "what it shows changes");
    }

    #[test]
    fn what_an_icon_has_open_is_not_in_the_bar() {
        let item = FakeElement::new("AXMenuItem")
            .titled("Quit Chat")
            .placed(Rect::new(1200.0, 40.0, 90.0, 20.0));
        let menu = FakeElement::new("AXMenu").around(&[item]);
        let desk = desk();
        desk.describe(CHAT, app(CHAT, &[icon(1200.0).around(&[menu])]));
        assert_eq!(found(&desk)[0], ("Chat".into(), 600));
        assert_eq!(found(&desk).len(), 3);
    }

    #[test]
    fn an_older_macos_gives_each_icon_a_window() {
        let desk = FakeDesk::new();
        desk.open_app(CHAT, "Chat", "org.example.chat");
        desk.show_menu_bar(1, BAR);
        for (id, pid, x) in [(2, AGENT, 1400.0), (3, CHAT, 1200.0)] {
            desk.show(Window {
                id,
                pid,
                owner: "Control Center".into(),
                layer: 25,
                area: Rect::new(x, 0.0, 30.0, 24.0),
                alpha: 1.0,
            });
        }
        desk.describe(AGENT, app(AGENT, &[icon(1400.0).titled("Clock")]));
        desk.describe(CHAT, app(CHAT, &[icon(1200.0)]));
        assert_eq!(found(&desk), named(&[("Chat", 600), ("Clock", 700)]));
    }

    #[test]
    fn our_own_icon_is_not_asked_for_nor_any_when_the_bar_does_not_show() {
        let shows = desk();
        let ours = app(OWN, &[icon(1100.0).titled("Freefall")]);
        let part = FakeElement::new("AXGroup").around(&[FakeElement::new("AXApplication").of(OWN)]);
        let shown = FakeElement::new("AXWindow").around(&[part]);
        let agent = app(AGENT, &[icon(1400.0).titled("Clock")]).with("AXWindows", Attribute::Elements(vec![shown]));
        shows.describe(AGENT, agent.clone());
        shows.describe(OWN, ours.clone());
        assert_eq!(found(&shows), named(&[("Clock", 700)]));
        shows.close_window(1);
        let reads = (agent.reads(), ours.reads());
        assert_eq!(found(&shows), []);
        assert_eq!(
            (agent.reads(), ours.reads()),
            reads,
            "a full screen has none, and nobody is asked"
        );
    }
}
