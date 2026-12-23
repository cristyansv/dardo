//! A made-up accessibility bus.

use std::collections::HashMap;

use freefall_console::privacy::ProcessProbe;

use super::roles::{ROLE_PASSWORD_TEXT, state};
use super::{NodeInfo, ObjRef, Source};

/// A scripted AT-SPI bus: two applications, one of them the target.
#[derive(Default)]
pub struct FakeBus {
    pub pids: HashMap<String, u32>,
    pub nodes: HashMap<ObjRef, (NodeInfo, Vec<ObjRef>, Option<String>)>,
    pub text_reads: Vec<ObjRef>,
    pub info_reads: Vec<ObjRef>,
    pub acted: Vec<(String, ObjRef)>,
}

pub fn obj(bus: &str, path: &str) -> ObjRef {
    ObjRef {
        bus: bus.into(),
        path: path.into(),
    }
}

pub fn showing() -> Vec<u32> {
    vec![
        (1 << state::ENABLED) | (1 << state::SENSITIVE) | (1 << state::SHOWING),
        0,
    ]
}

impl FakeBus {
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &mut self,
        o: ObjRef,
        role_name: &str,
        role: u32,
        name: &str,
        ext: [i32; 4],
        kids: Vec<ObjRef>,
        text: Option<&str>,
    ) {
        let mut interfaces = vec![
            "org.a11y.atspi.Accessible".to_string(),
            "org.a11y.atspi.Component".to_string(),
        ];
        if text.is_some() {
            interfaces.push("org.a11y.atspi.Text".into());
            interfaces.push("org.a11y.atspi.EditableText".into());
        }
        let info = NodeInfo {
            role,
            role_name: role_name.into(),
            name: name.into(),
            description: String::new(),
            states: if role_name == "application" {
                vec![0, 0]
            } else {
                showing()
            },
            interfaces,
            extents: Some(ext),
            in_window: None,
        };
        self.nodes.insert(o, (info, kids, text.map(str::to_string)));
    }

    /// Target app `:1.5` (pid 10): window > [Name entry, password, Go button, hidden panel > secret button,
    /// a plug embedded from the other app, a plug on the target's second connection `:1.7`].
    /// Other app `:1.9` (pid 20): one button.
    pub fn fixture() -> FakeBus {
        let mut b = FakeBus::default();
        b.pids.insert(":1.5".into(), 10);
        b.pids.insert(":1.7".into(), 10);
        b.pids.insert(":1.9".into(), 20);
        let root = "/org/a11y/atspi/accessible/root";
        b.add(
            obj(":1.5", root),
            "application",
            75,
            "gtk_fixture",
            [0, 0, 0, 0],
            vec![obj(":1.5", "/w")],
            None,
        );
        b.add(
            obj(":1.5", "/w"),
            "frame",
            23,
            "Freefall Fixture",
            [100, 100, 400, 300],
            vec![
                obj(":1.5", "/name"),
                obj(":1.5", "/pw"),
                obj(":1.5", "/go"),
                obj(":1.5", "/hidden"),
                obj(":1.9", "/b"),
                obj(":1.7", "/plug"),
            ],
            None,
        );
        b.add(
            obj(":1.7", "/plug"),
            "push button",
            43,
            "Plug",
            [110, 210, 80, 30],
            vec![],
            None,
        );
        b.add(
            obj(":1.5", "/name"),
            "text",
            61,
            "Name",
            [110, 110, 200, 24],
            vec![],
            Some("Ada"),
        );
        b.add(
            obj(":1.5", "/pw"),
            "password text",
            ROLE_PASSWORD_TEXT,
            "Password",
            [110, 140, 200, 24],
            vec![obj(":1.5", "/pw/inner")],
            Some("hunter2"),
        );
        b.add(
            obj(":1.5", "/pw/inner"),
            "label",
            29,
            "inner",
            [110, 140, 10, 10],
            vec![],
            None,
        );
        b.add(
            obj(":1.5", "/go"),
            "push button",
            43,
            "Go",
            [110, 170, 80, 30],
            vec![],
            None,
        );
        b.add(
            obj(":1.5", "/hidden"),
            "panel",
            39,
            "Hidden",
            [0, 0, 10, 10],
            vec![obj(":1.5", "/secret")],
            None,
        );
        b.nodes.get_mut(&obj(":1.5", "/hidden")).unwrap().0.states = vec![1 << state::ENABLED, 0];
        b.add(
            obj(":1.5", "/secret"),
            "push button",
            43,
            "Secret",
            [0, 0, 10, 10],
            vec![],
            None,
        );
        b.add(
            obj(":1.9", root),
            "application",
            75,
            "other",
            [0, 0, 0, 0],
            vec![obj(":1.9", "/b")],
            None,
        );
        b.add(
            obj(":1.9", "/b"),
            "push button",
            43,
            "Other app",
            [0, 0, 50, 20],
            vec![],
            None,
        );
        b
    }
}

impl Source for FakeBus {
    fn apps(&mut self) -> Result<Vec<ObjRef>, String> {
        let root = "/org/a11y/atspi/accessible/root";
        let mut apps: Vec<ObjRef> = self
            .pids
            .keys()
            .map(|b| obj(b, root))
            .filter(|o| self.nodes.contains_key(o))
            .collect();
        apps.sort_by(|a, b| a.bus.cmp(&b.bus));
        Ok(apps)
    }
    fn pid(&mut self, bus: &str) -> Option<u32> {
        self.pids.get(bus).copied()
    }
    fn info(&mut self, o: &ObjRef) -> Result<NodeInfo, String> {
        self.info_reads.push(o.clone());
        self.nodes.get(o).map(|n| n.0.clone()).ok_or("gone".into())
    }
    fn children(&mut self, o: &ObjRef) -> Result<Vec<ObjRef>, String> {
        self.nodes.get(o).map(|n| n.1.clone()).ok_or("gone".into())
    }
    fn text(&mut self, o: &ObjRef, _max: i32) -> Option<String> {
        self.text_reads.push(o.clone());
        self.nodes.get(o).and_then(|n| n.2.clone())
    }
    fn do_action(&mut self, o: &ObjRef, _preferred: &[&str]) -> Result<(), String> {
        self.acted.push(("press".into(), o.clone()));
        Ok(())
    }
    fn grab_focus(&mut self, o: &ObjRef) -> Result<(), String> {
        self.acted.push(("focus".into(), o.clone()));
        Ok(())
    }
    fn insert_text(&mut self, o: &ObjRef, text: &str) -> Result<(), String> {
        self.acted.push((format!("insert {text}"), o.clone()));
        Ok(())
    }
}

pub struct Alive(pub HashMap<u32, u64>);

impl ProcessProbe for Alive {
    fn start_time(&self, pid: u32) -> Option<u64> {
        self.0.get(&pid).copied()
    }
}
