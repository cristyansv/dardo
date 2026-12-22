//! A desk without a Mac behind it. Tests put on it what they need.

use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use crate::desk::{App, Desk, Window};
use crate::element::{Attribute, Element, Handle};
use crate::place::{Display, Point, Rect};
use crate::process::Process;

/// An element that holds what it was told, and remembers what was done to it.
pub struct FakeElement {
    me: Weak<FakeElement>,
    state: Mutex<State>,
    reads: AtomicUsize,
}

#[derive(Default)]
struct State {
    pid: i32,
    attributes: HashMap<String, Attribute>,
    /// Attributes a caller may set. A set one holds the new value.
    settable: Vec<String>,
    /// Set without effect: the app says yes and shows nothing.
    deaf: Vec<String>,
    actions: Vec<String>,
    done: Vec<String>,
}

impl FakeElement {
    pub fn new(role: &str) -> Arc<FakeElement> {
        let element = Arc::new_cyclic(|me| FakeElement {
            me: me.clone(),
            state: Mutex::default(),
            reads: AtomicUsize::new(0),
        });
        element.with("AXRole", Attribute::Text(role.into()))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    fn change(self: Arc<Self>, change: impl FnOnce(&mut State)) -> Arc<Self> {
        change(&mut self.state());
        self
    }

    pub fn of(self: Arc<Self>, pid: i32) -> Arc<Self> {
        self.change(|state| state.pid = pid)
    }

    pub fn with(self: Arc<Self>, name: &str, value: Attribute) -> Arc<Self> {
        self.change(|state| {
            state.attributes.insert(name.into(), value);
        })
    }

    pub fn titled(self: Arc<Self>, title: &str) -> Arc<Self> {
        self.with("AXTitle", Attribute::Text(title.into()))
    }

    pub fn holding(self: Arc<Self>, value: &str) -> Arc<Self> {
        self.with("AXValue", Attribute::Text(value.into()))
    }

    pub fn placed(self: Arc<Self>, area: Rect) -> Arc<Self> {
        self.with("AXPosition", Attribute::Point(Point::new(area.x, area.y)))
            .with("AXSize", Attribute::Size(area.w, area.h))
    }

    /// Takes the children in: they know their parent.
    pub fn around(self: Arc<Self>, children: &[Arc<FakeElement>]) -> Arc<Self> {
        let pid = self.state().pid;
        for child in children {
            let mut child = child.state();
            child
                .attributes
                .insert("AXParent".into(), Attribute::Element(self.clone()));
            if child.pid == 0 {
                child.pid = pid;
            }
        }
        let children = children.iter().map(|child| child.clone() as Handle).collect();
        self.with("AXChildren", Attribute::Elements(children))
    }

    /// Attributes a caller may set.
    pub fn taking(self: Arc<Self>, names: &[&str]) -> Arc<Self> {
        self.change(|state| state.settable.extend(names.iter().map(|name| name.to_string())))
    }

    /// Says it took them, and stays as it was.
    pub fn deaf_to(self: Arc<Self>, names: &[&str]) -> Arc<Self> {
        self.change(|state| {
            state.settable.extend(names.iter().map(|name| name.to_string()));
            state.deaf.extend(names.iter().map(|name| name.to_string()));
        })
    }

    pub fn doing(self: Arc<Self>, actions: &[&str]) -> Arc<Self> {
        self.change(|state| state.actions.extend(actions.iter().map(|name| name.to_string())))
    }

    /// Its window closed.
    pub fn forget(&self) {
        let mut state = self.state();
        state.attributes.clear();
        state.settable.clear();
        state.actions.clear();
    }

    /// Actions performed on it and attributes set, in order.
    pub fn done(&self) -> Vec<String> {
        self.state().done.clone()
    }

    /// How often somebody asked it for attributes.
    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::Relaxed)
    }
}

impl Element for FakeElement {
    fn pid(&self) -> i32 {
        self.state().pid
    }

    fn read(&self, names: &[&str]) -> Vec<Option<Attribute>> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        let state = self.state();
        names.iter().map(|name| state.attributes.get(*name).cloned()).collect()
    }

    fn can_set(&self, name: &str) -> bool {
        self.state().settable.iter().any(|settable| settable == name)
    }

    fn set(&self, name: &str, value: Attribute) -> bool {
        if !self.can_set(name) {
            return false;
        }
        let mut state = self.state();
        state.done.push(format!("{name} = {value:?}"));
        if !state.deaf.iter().any(|deaf| deaf == name) {
            state.attributes.insert(name.into(), value);
        }
        true
    }

    fn actions(&self) -> Vec<String> {
        self.state().actions.clone()
    }

    fn perform(&self, action: &str) -> bool {
        let mut state = self.state();
        let can = state.actions.iter().any(|name| name == action);
        if can {
            state.done.push(action.into());
        }
        can
    }

    /// The deepest one there.
    fn at(&self, point: Point) -> Option<Handle> {
        let me: Handle = self.me.upgrade()?;
        let deeper = me.children().into_iter().rev().find_map(|child| child.at(point));
        let here = me.facts()?.area.is_some_and(|area| area.contains(point));
        deeper.or(here.then_some(me))
    }

    fn is(&self, other: &dyn Element) -> bool {
        let other = other.as_any().downcast_ref::<FakeElement>();
        other.is_some_and(|other| std::ptr::eq(self, other))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// One screen of 1440 x 900 points, and nothing on it yet.
pub struct FakeDesk {
    on: Mutex<On>,
}

struct On {
    displays: Vec<Display>,
    pointer: Point,
    windows: Vec<Window>,
    apps: Vec<App>,
    front: Option<i32>,
    elements: HashMap<i32, Handle>,
}

impl Default for FakeDesk {
    fn default() -> FakeDesk {
        FakeDesk {
            on: Mutex::new(On {
                displays: vec![Display {
                    id: 1,
                    area: Rect::new(0.0, 0.0, 1440.0, 900.0),
                    scale: 2.0,
                }],
                pointer: Point::default(),
                windows: Vec::new(),
                apps: Vec::new(),
                front: None,
                elements: HashMap::new(),
            }),
        }
    }
}

impl FakeDesk {
    pub fn new() -> FakeDesk {
        FakeDesk::default()
    }

    fn on(&self) -> MutexGuard<'_, On> {
        self.on.lock().unwrap()
    }

    pub fn add_display(&self, display: Display) {
        self.on().displays.push(display);
    }

    pub fn point(&self, at: Point) {
        self.on().pointer = at;
    }

    /// It comes to the front.
    pub fn open_app(&self, pid: i32, name: &str, bundle: &str) {
        let mut on = self.on();
        on.apps.push(App {
            pid,
            name: name.into(),
            bundle: Some(bundle.into()),
            path: Some(format!("/Applications/{name}.app").into()),
            program: Some(name.into()),
            in_dock: true,
        });
        on.front = Some(pid);
    }

    /// With its windows.
    pub fn quit(&self, pid: i32) {
        let mut on = self.on();
        on.apps.retain(|app| app.pid != pid);
        on.windows.retain(|window| window.pid != pid);
        on.elements.remove(&pid);
        on.front = on.front.filter(|front| *front != pid);
    }

    pub fn bring_forward(&self, pid: i32) {
        self.on().front = Some(pid);
    }

    /// Over the others.
    pub fn open_window(&self, id: u32, pid: i32, area: Rect) {
        self.show(Window {
            id,
            pid,
            owner: String::new(),
            layer: 0,
            area,
            alpha: 1.0,
        });
    }

    /// Over the others, of any layer.
    pub fn show(&self, mut window: Window) {
        let mut on = self.on();
        if window.owner.is_empty() {
            let app = on.apps.iter().find(|app| app.pid == window.pid);
            window.owner = app.map(|app| app.name.clone()).unwrap_or_default();
        }
        on.windows.insert(0, window);
    }

    pub fn close_window(&self, id: u32) {
        self.on().windows.retain(|window| window.id != id);
    }

    /// What accessibility says of an app.
    pub fn describe(&self, pid: i32, app: Handle) {
        self.on().elements.insert(pid, app);
    }
}

impl Desk for FakeDesk {
    fn displays(&self) -> Vec<Display> {
        self.on().displays.clone()
    }

    fn pointer(&self) -> Point {
        self.on().pointer
    }

    fn windows(&self) -> Vec<Window> {
        self.on().windows.clone()
    }

    fn apps(&self) -> Vec<App> {
        self.on().apps.clone()
    }

    fn front(&self) -> Option<App> {
        let on = self.on();
        on.apps.iter().find(|app| Some(app.pid) == on.front).cloned()
    }

    fn process(&self, pid: i32) -> Option<Process> {
        let running = self.on().apps.iter().any(|app| app.pid == pid);
        running.then_some(Process { pid, started: 1 })
    }

    fn elements(&self, pid: i32) -> Handle {
        let known = self.on().elements.get(&pid).cloned();
        known.unwrap_or_else(|| FakeElement::new("AXApplication").of(pid))
    }
}
