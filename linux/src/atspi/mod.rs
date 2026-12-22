//! The walk over the accessibility tree of one application (AT-SPI).
//!
//! The walk is pure over [`Source`]: the real source talks D-Bus
//! (`atspi_dbus`, Linux only), tests use a scripted one. Rules it keeps:
//!
//! - Only the application whose D-Bus connection pid is the bound target
//!   (and whose /proc start time matches) is walked. Other applications'
//!   trees are never read: for them only the pid of the connection is asked.
//! - Password text is never read: no Text call is made on it, and nothing
//!   under it is walked or listed.
//! - Hidden subtrees (no SHOWING state) are skipped, and the walk is capped.

mod roles;
#[cfg(test)]
pub mod testing;

use std::collections::HashMap;

use freefall_console::plan::Mapping;
use freefall_console::privacy::{AxNode, ProcessProbe, TargetBinding};

use self::roles::{has_state, is_dialog, is_secure, role, state};

/// An accessible object: D-Bus unique name of its application plus object path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ObjRef {
    pub bus: String,
    pub path: String,
}

/// What one Accessible call batch returns for a node.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodeInfo {
    pub role: u32,
    pub role_name: String,
    pub name: String,
    pub description: String,
    pub states: Vec<u32>,
    pub interfaces: Vec<String>,
    /// Component.GetExtents in screen coordinates, when it has Component.
    pub extents: Option<[i32; 4]>,
}

impl NodeInfo {
    pub fn has(&self, iface: &str) -> bool {
        self.interfaces
            .iter()
            .any(|i| i == iface || i.rsplit('.').next() == Some(iface))
    }
}

/// The D-Bus side of AT-SPI. The walk calls `text` only for nodes that are
/// not password text.
pub trait Source {
    /// Applications registered with the AT-SPI registry (their root objects).
    fn apps(&mut self) -> Result<Vec<ObjRef>, String>;
    /// Unix pid of the D-Bus connection that owns `bus`.
    fn pid(&mut self, bus: &str) -> Option<u32>;
    fn info(&mut self, obj: &ObjRef) -> Result<NodeInfo, String>;
    fn children(&mut self, obj: &ObjRef) -> Result<Vec<ObjRef>, String>;
    /// Text interface contents, at most `max` characters.
    fn text(&mut self, obj: &ObjRef, max: i32) -> Option<String>;
    /// Application name (the root accessible's Name), for `--private`.
    fn app_name(&mut self, app: &ObjRef) -> Option<String> {
        self.info(app).ok().map(|i| i.name)
    }
    /// Action.DoAction on the first action named in `preferred`. An element
    /// with none of them is refused: action 0 could be anything.
    fn do_action(&mut self, obj: &ObjRef, preferred: &[&str]) -> Result<(), String>;
    fn grab_focus(&mut self, obj: &ObjRef) -> Result<(), String>;
    /// EditableText.InsertText at the caret (the end when there is none).
    fn insert_text(&mut self, obj: &ObjRef, text: &str) -> Result<(), String>;
}

pub const MAX_NODES: usize = 3000;
pub const MAX_DEPTH: usize = 48;
pub const MAX_TEXT: i32 = 500;
/// Actions tried in order for `press #N`.
pub const PRESS_ACTIONS: [&str; 6] = ["click", "press", "activate", "toggle", "jump", "open"];

/// Index of the first `preferred` action of an element with `count`
/// actions, matched on each action's untranslated name (Action.GetName).
/// GetActions and GetLocalizedName give the desktop language's name
/// ("Klicken" in German, "clicar" in Portuguese), which never matches the
/// English list. `untranslated(i)` is None when GetName fails; that index
/// then falls back to its name from GetActions, `localized[i]`.
pub fn press_action_index(
    count: usize,
    localized: &[String],
    mut untranslated: impl FnMut(i32) -> Option<String>,
    preferred: &[&str],
) -> Option<i32> {
    let names: Vec<String> = (0..count)
        .map(|i| {
            untranslated(i as i32)
                .or_else(|| localized.get(i).cloned())
                .unwrap_or_default()
                .to_lowercase()
        })
        .collect();
    preferred
        .iter()
        .find_map(|p| names.iter().position(|n| n == p))
        .map(|i| i as i32)
}

/// One listed element and the object it came from (for acting on it).
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub role: String,
    pub title: Option<String>,
    pub label: Option<String>,
    pub rect: [i64; 4],
    pub obj: ObjRef,
}

/// The bound target's application roots: only connections whose pid is the
/// target and whose process start time still matches.
pub fn target_apps(
    src: &mut dyn Source,
    target: TargetBinding,
    probe: &dyn ProcessProbe,
) -> Result<Vec<ObjRef>, String> {
    let mut out = Vec::new();
    for app in src.apps()? {
        if src.pid(&app.bus) == Some(target.pid) && probe.start_time(target.pid) == Some(target.start_time) {
            out.push(app);
        }
    }
    Ok(out)
}

struct Walk<'a> {
    src: &'a mut dyn Source,
    target: TargetBinding,
    probe: &'a dyn ProcessProbe,
    /// Every bus name met so far, and whether it is the target's.
    buses: HashMap<String, bool>,
    picture: Mapping,
    nodes: usize,
    listed: Vec<Listed>,
}

impl Walk<'_> {
    /// A child can live on another connection (an embedded plug, a
    /// misbehaving toolkit): it is walked only when that connection's pid
    /// is the target too.
    fn owned_by_target(&mut self, bus: &str) -> bool {
        if let Some(ok) = self.buses.get(bus) {
            return *ok;
        }
        let ok = self.src.pid(bus) == Some(self.target.pid)
            && self.probe.start_time(self.target.pid) == Some(self.target.start_time);
        self.buses.insert(bus.to_string(), ok);
        ok
    }

    fn node(&mut self, obj: &ObjRef, depth: usize) -> Option<AxNode> {
        if depth > MAX_DEPTH || self.nodes >= MAX_NODES {
            return None;
        }
        self.nodes += 1;
        let info = self.src.info(obj).ok()?;
        // The application root has no SHOWING state; below it, hidden
        // subtrees (other tabs, closed menus) are skipped.
        if depth > 0 && !has_state(&info.states, state::SHOWING) {
            return None;
        }
        let secure = is_secure(info.role, &info.role_name);
        let extents = info.extents.map(|extents| extents.map(f64::from));
        let mut node = AxNode {
            role: if secure { "field" } else { role(&info.role_name) }.into(),
            title: some(&info.name),
            label: some(&info.description),
            enabled: has_state(&info.states, state::ENABLED) || has_state(&info.states, state::SENSITIVE),
            secure,
            owner: Some(self.target),
            rect: extents.map_or([0; 4], |extents| self.picture.to_picture(extents)),
            ..AxNode::default()
        };
        // Of protected text nobody asks what it says or what is in it.
        if secure {
            return Some(node);
        }
        node.dialog = is_dialog(info.role, &info.role_name);
        if matches!(&node.role[..], "field" | "terminal") && info.has("Text") {
            node.value = self.src.text(obj, MAX_TEXT);
        }
        self.listed.push(Listed {
            role: node.role.clone(),
            title: node.title.clone(),
            label: node.label.clone(),
            rect: node.rect,
            obj: obj.clone(),
        });
        for child in self.src.children(obj).unwrap_or_default() {
            if child.bus == obj.bus || self.owned_by_target(&child.bus) {
                node.children.extend(self.node(&child, depth + 1));
            }
        }
        Some(node)
    }
}

fn some(text: &str) -> Option<String> {
    (!text.trim().is_empty()).then(|| text.to_owned())
}

/// Walk the target's applications into nodes (rects in frame pixels), and
/// the objects behind every listable node.
pub fn read_tree(
    src: &mut dyn Source,
    target: TargetBinding,
    probe: &dyn ProcessProbe,
    picture: Mapping,
) -> Result<(Vec<AxNode>, Vec<Listed>), String> {
    let apps = target_apps(src, target, probe)?;
    let buses = apps.iter().map(|a| (a.bus.clone(), true)).collect();
    let mut w = Walk {
        src,
        target,
        probe,
        buses,
        picture,
        nodes: 0,
        listed: Vec::new(),
    };
    let roots = apps.iter().filter_map(|app| w.node(app, 0)).collect();
    Ok((roots, w.listed))
}

/// The listed object an element of the table refers to (same role, title,
/// label and rect as the last walk saw).
pub fn find<'a>(
    listed: &'a [Listed],
    role: &str,
    title: Option<&String>,
    label: Option<&String>,
    rect: [i64; 4],
) -> Option<&'a Listed> {
    listed
        .iter()
        .find(|l| l.role == role && l.title.as_ref() == title && l.label.as_ref() == label && l.rect == rect)
}

#[cfg(test)]
mod tests {
    use freefall_console::privacy::element_table;

    use super::roles::ROLE_DIALOG;
    use super::testing::{Alive, FakeBus, obj};
    use super::*;

    /// Of the area the window of the fixture is in.
    fn picture(frame: [u32; 2]) -> Mapping {
        Mapping {
            region: [100.0, 100.0, 400.0, 300.0],
            frame,
        }
    }

    #[test]
    fn a_press_is_found_whatever_the_desktop_language() {
        // GTK under LANG=de_DE names a button's action "Klicken" in
        // GetActions; GetName(0) still says "click".
        let localized = vec!["Klicken".to_string()];
        let untranslated = |i: i32| (i == 0).then(|| "click".to_string());
        assert_eq!(press_action_index(1, &localized, untranslated, &PRESS_ACTIONS), Some(0));

        // A check box under pt_BR: "alternar" is "toggle", and the
        // preferred order still holds across indexes.
        let localized = vec!["alternar".to_string(), "clicar".to_string()];
        let names = ["toggle", "click"];
        let untranslated = |i: i32| names.get(i as usize).map(|n| n.to_string());
        assert_eq!(press_action_index(2, &localized, untranslated, &PRESS_ACTIONS), Some(1));
    }

    #[test]
    fn an_unknown_action_is_never_pressed_in_any_language() {
        // "Löschen" is "delete": no press-like name, so nothing is chosen,
        // even though it is action 0.
        let localized = vec!["Löschen".to_string()];
        let untranslated = |_: i32| Some("delete".to_string());
        assert_eq!(press_action_index(1, &localized, untranslated, &PRESS_ACTIONS), None);
        assert_eq!(press_action_index(0, &[], |_: i32| None, &PRESS_ACTIONS), None);
    }

    #[test]
    fn a_failed_get_name_falls_back_to_the_listed_name() {
        // An English desktop's listed names are the untranslated ones.
        let localized = vec!["expand".to_string(), "Press".to_string()];
        assert_eq!(
            press_action_index(2, &localized, |_: i32| None, &PRESS_ACTIONS),
            Some(1)
        );
    }

    #[test]
    fn walks_only_the_target_and_never_reads_password_text() {
        let mut bus = FakeBus::fixture();
        let target = TargetBinding { pid: 10, start_time: 7 };
        let probe = Alive(HashMap::from([(10, 7), (20, 9)]));
        // Frame shows global [100,100,400,300] at 800x600 (scale 2).
        let (roots, listed) = read_tree(&mut bus, target, &probe, picture([800, 600])).unwrap();
        assert!(
            bus.info_reads.iter().all(|o| o.bus != ":1.9"),
            "the other app's objects are never read, even embedded"
        );
        assert!(
            bus.info_reads.contains(&obj(":1.7", "/plug")),
            "the target's own second connection is read"
        );
        assert_eq!(
            bus.text_reads,
            vec![obj(":1.5", "/name")],
            "password text is never read"
        );
        assert!(
            !bus.info_reads.contains(&obj(":1.5", "/pw/inner")),
            "nothing under a password field is walked"
        );
        assert!(
            !bus.info_reads.contains(&obj(":1.5", "/secret")),
            "hidden subtrees are skipped"
        );
        let (table, _) = element_table(&roots, target, [800, 600]);
        let rows: Vec<_> = table
            .iter()
            .map(|e| {
                (
                    e.role.as_str(),
                    e.title.clone().unwrap(),
                    e.value.clone(),
                    [e.x, e.y, e.w, e.h],
                )
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                ("field", "Name".to_string(), Some("Ada".to_string()), [20, 20, 400, 48]),
                ("button", "Go".to_string(), None, [20, 140, 160, 60]),
                ("button", "Plug".to_string(), None, [20, 220, 160, 60]),
            ]
        );
        let go = find(&listed, "button", Some(&"Go".to_string()), None, [20, 140, 160, 60]).unwrap();
        assert_eq!(go.obj, obj(":1.5", "/go"));
        assert!(find(&listed, "field", Some(&"Password".to_string()), None, [20, 80, 400, 48]).is_none());

        // A reused pid (other start time) reads nothing at all.
        let mut bus = FakeBus::fixture();
        let reused = TargetBinding {
            pid: 10,
            start_time: 99,
        };
        let (roots, listed) = read_tree(&mut bus, reused, &probe, picture([400, 300])).unwrap();
        assert!(roots.is_empty() && listed.is_empty() && bus.info_reads.is_empty());
    }

    #[test]
    fn a_button_in_a_dialog_carries_its_text() {
        // The last one is a translated name: its number says what it is.
        for (name, role) in [
            ("dialog", 0),
            ("alert", 0),
            ("file chooser", 0),
            ("Dialogfenster", ROLE_DIALOG),
        ] {
            let mut bus = FakeBus::fixture();
            let [dialog, message, ok] = ["/dlg", "/dlg/msg", "/dlg/ok"].map(|path| obj(":1.5", path));
            let inside = vec![message.clone(), ok.clone()];
            bus.add(
                dialog.clone(),
                name,
                role,
                "Delete report?",
                [150, 150, 200, 100],
                inside,
                None,
            );
            let words = "This cannot be undone.";
            bus.add(message, "label", 29, words, [160, 160, 150, 20], vec![], None);
            bus.add(ok, "push button", 43, "OK", [160, 200, 60, 20], vec![], None);
            bus.nodes.get_mut(&obj(":1.5", "/w")).unwrap().1.push(dialog);
            let target = TargetBinding { pid: 10, start_time: 7 };
            let probe = Alive(HashMap::from([(10, 7)]));
            let (roots, _) = read_tree(&mut bus, target, &probe, picture([400, 300])).unwrap();
            let (table, _) = element_table(&roots, target, [400, 300]);
            let about = |title: &str| {
                let mut rows = table.iter();
                let row = rows.find(|row| row.title.as_deref() == Some(title)).unwrap();
                row.dialog.clone()
            };
            assert_eq!(
                about("OK").as_deref(),
                Some("Delete report? This cannot be undone."),
                "{name}"
            );
            assert_eq!(about("Go"), None, "{name}");
        }
    }
}
