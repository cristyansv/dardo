//! A desk without a Mac behind it. Tests put on it what they need.

mod this_mac;

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use crate::desk::{App, Desk, MENU_BAR, WINDOW_SERVER, Window};
use crate::element::{Answer, Attribute, Element, Handle, Unanswered};
use crate::place::{Display, Point, Rect};
use crate::process::Process;
pub use this_mac::{app_behind, on_this_mac};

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
    /// What it does not say, and why.
    silent: HashMap<String, Unanswered>,
    /// Attributes a caller may set. A set one holds the new value.
    settable: Vec<String>,
    /// Set without effect: the app says yes and shows nothing.
    deaf: Vec<String>,
    /// How many reads it takes to show what was set, and what waits for it.
    late: usize,
    coming: Option<(usize, String, Attribute)>,
    is_field: bool,
    form: Option<fn(&str) -> String>,
    is_busy_after: bool,
    meanwhile: Option<Arc<dyn Fn() + Send + Sync>>,
    actions: Vec<String>,
    /// Where it is on its way into view, each after some time, and when that
    /// began.
    way: Vec<(Duration, Rect)>,
    began: Option<Instant>,
    done: Vec<String>,
    asked: HashSet<String>,
}

const SHOW: &str = "AXScrollToVisible";

impl State {
    fn glide(&mut self) {
        let Some(began) = self.began else { return };
        let mut reached = self.way.iter().filter(|(after, _)| *after <= began.elapsed());
        if let Some((_, Rect { x, y, w, h })) = reached.next_back().copied() {
            self.show("AXPosition".into(), Attribute::Point(Point::new(x, y)));
            self.show("AXSize".into(), Attribute::Size(w, h));
        }
    }

    fn show(&mut self, name: String, value: Attribute) {
        match (&*name, value) {
            ("AXSelectedText", Attribute::Text(text)) if self.is_field => self.write(&text),
            (_, value) => {
                self.attributes.insert(name, value);
            }
        }
        if let (Some(form), Some(Attribute::Text(text))) = (self.form, self.attributes.get_mut("AXValue")) {
            *text = form(text);
        }
    }

    /// Over what is selected; at the end when nobody said where.
    fn write(&mut self, text: &str) {
        let old = self.attributes.get("AXValue").cloned().and_then(Attribute::text);
        let mut units: Vec<u16> = old.unwrap_or_default().encode_utf16().collect();
        let range = self.attributes.get("AXSelectedTextRange").cloned();
        let (start, length) = range.and_then(Attribute::range).unwrap_or((units.len(), 0));
        let new: Vec<u16> = text.encode_utf16().collect();
        let caret = start + new.len();
        units.splice(start..start + length, new);
        let value = Attribute::Text(String::from_utf16_lossy(&units));
        self.attributes.insert("AXValue".into(), value);
        self.attributes
            .insert("AXSelectedTextRange".into(), Attribute::Range(caret, 0));
    }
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

    /// Text set as its selection goes into its value, as in a real field.
    pub fn writing(self: Arc<Self>) -> Arc<Self> {
        self.change(|state| state.is_field = true).taking(&[
            "AXSelectedText",
            "AXSelectedTextRange",
            "AXValue",
            "AXFocused",
        ])
    }

    /// Gives whatever is written in it a form of its own.
    pub fn writing_as(self: Arc<Self>, form: fn(&str) -> String) -> Arc<Self> {
        self.change(|state| state.form = Some(form))
    }

    /// Has no answer any more once it got a text: its app is busy with it.
    pub fn busy_after_a_text(self: Arc<Self>) -> Arc<Self> {
        self.change(|state| state.is_busy_after = true)
    }

    /// What happens each time its app thinks about an answer.
    pub fn meanwhile(self: Arc<Self>, happens: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        self.change(|state| state.meanwhile = Some(Arc::new(happens)))
    }

    /// Shows what was set only when it was read that many times.
    pub fn late(self: Arc<Self>, reads: usize) -> Arc<Self> {
        self.change(|state| state.late = reads)
    }

    pub fn doing(self: Arc<Self>, actions: &[&str]) -> Arc<Self> {
        self.change(|state| state.actions.extend(actions.iter().map(|name| name.to_string())))
    }

    /// Has no answer for that attribute.
    pub fn silent_on(self: Arc<Self>, name: &str, why: Unanswered) -> Arc<Self> {
        self.change(|state| {
            state.silent.insert(name.into(), why);
        })
    }

    /// `AXScrollToVisible` brings it there.
    pub fn coming_to(self: Arc<Self>, area: Rect) -> Arc<Self> {
        self.gliding(&[(0, area)])
    }

    /// The same by a way: how many milliseconds later it is where.
    pub fn gliding(self: Arc<Self>, way: &[(u64, Rect)]) -> Arc<Self> {
        let after = |&(ms, area): &(u64, Rect)| (Duration::from_millis(ms), area);
        self.change(|state| state.way = way.iter().map(after).collect())
            .doing(&[SHOW])
    }

    /// Its window closed.
    pub fn forget(&self) {
        let mut state = self.state();
        state.attributes.clear();
        state.settable.clear();
        state.actions.clear();
    }

    fn think(&self) {
        let meanwhile = self.state().meanwhile.clone();
        if let Some(happens) = meanwhile {
            happens();
        }
    }

    /// Actions performed on it and attributes set, in order.
    pub fn done(&self) -> Vec<String> {
        self.state().done.clone()
    }

    /// How often somebody asked it for attributes.
    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::Relaxed)
    }

    pub fn was_asked(&self, name: &str) -> bool {
        self.state().asked.contains(name)
    }
}

impl Element for FakeElement {
    fn pid(&self) -> i32 {
        self.state().pid
    }

    fn ask(&self, names: &[&str]) -> Vec<Answer<Attribute>> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.think();
        let mut state = self.state();
        state.asked.extend(names.iter().map(|name| name.to_string()));
        state.glide();
        match state.coming.take() {
            Some((0, name, value)) => state.show(name, value),
            Some((reads, name, value)) => state.coming = Some((reads - 1, name, value)),
            None => {}
        }
        let answer = |name: &&str| match state.silent.get(*name) {
            Some(why) => Err(*why),
            None => Ok(state.attributes.get(*name).cloned()),
        };
        names.iter().map(answer).collect()
    }

    /// Under the names of Apple's questions.
    fn at_caret(&self) -> Answer<Handle> {
        let caret = self.ask(&["AXUIElementForTextMarker"]).remove(0)?;
        Ok(caret.and_then(Attribute::element))
    }

    /// What it has under that name is all there is to find: of the wanted
    /// kind, when that is headings, and with the words.
    fn search(&self, key: &str, words: Option<&str>, most: usize) -> Answer<Vec<Handle>> {
        let found = self.ask(&["AXUIElementsForSearchPredicate"]).remove(0)?;
        let is_wanted = |element: &Handle| {
            let is_kind = key != "AXHeadingSearchKey" || element.text("AXRole").as_deref() == Some("AXHeading");
            let has = |words: &str| {
                ["AXTitle", "AXValue"]
                    .iter()
                    .any(|name| element.text(name).is_some_and(|text| text.contains(words)))
            };
            is_kind && words.is_none_or(has)
        };
        let found = found.and_then(Attribute::elements);
        Ok(found.map(|found| found.into_iter().filter(is_wanted).take(most).collect()))
    }

    fn can_set(&self, name: &str) -> bool {
        self.think();
        self.state().settable.iter().any(|settable| settable == name)
    }

    fn set(&self, name: &str, value: Attribute) -> bool {
        let mut state = self.state();
        if !state.settable.iter().any(|settable| settable == name) {
            return false;
        }
        state.done.push(format!("{name} = {value:?}"));
        if state.is_busy_after && matches!(value, Attribute::Text(_)) {
            state.silent.insert("AXValue".into(), Unanswered::NoReply);
        }
        if state.deaf.iter().any(|deaf| deaf == name) {
            return true;
        }
        match state.late {
            0 => state.show(name.into(), value),
            reads => state.coming = Some((reads, name.into(), value)),
        }
        true
    }

    fn actions(&self) -> Vec<String> {
        self.think();
        self.state().actions.clone()
    }

    fn perform(&self, action: &str) -> bool {
        let mut state = self.state();
        let can = state.actions.iter().any(|name| name == action);
        if can {
            state.done.push(action.into());
        }
        if can && action == SHOW {
            state.began = Some(Instant::now());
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
    see_through: HashSet<u32>,
    apps: Vec<App>,
    /// How many apps were ever opened, and when each of these was.
    opened: u64,
    starts: HashMap<i32, u64>,
    front: Option<i32>,
    typing: Answer<i32>,
    types_in_secret: bool,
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
                see_through: HashSet::new(),
                apps: Vec::new(),
                opened: 0,
                starts: HashMap::new(),
                front: None,
                typing: Err(Unanswered::NoReply),
                types_in_secret: false,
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

    /// Somebody unplugs one, or changes how much it shows.
    pub fn have_displays(&self, displays: &[Display]) {
        self.on().displays = displays.to_vec();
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
        on.opened += 1;
        let start = on.opened;
        on.starts.insert(pid, start);
        on.front = Some(pid);
    }

    /// Where it lies on the disk.
    pub fn lies_at(&self, pid: i32, path: &Path) {
        let mut on = self.on();
        let app = on.apps.iter_mut().find(|app| app.pid == pid);
        app.expect("it runs").path = Some(path.into());
    }

    /// It works in the background only.
    pub fn leave_the_dock(&self, pid: i32) {
        let mut on = self.on();
        let app = on.apps.iter_mut().find(|app| app.pid == pid);
        app.expect("it runs").in_dock = false;
    }

    /// With its windows.
    pub fn quit(&self, pid: i32) {
        let mut on = self.on();
        on.apps.retain(|app| app.pid != pid);
        on.windows.retain(|window| window.pid != pid);
        on.elements.remove(&pid);
        on.starts.remove(&pid);
        on.front = on.front.filter(|front| *front != pid);
    }

    pub fn bring_forward(&self, pid: i32) {
        self.on().front = Some(pid);
    }

    /// What the system says of who gets the keys. By default it does not.
    pub fn say_who_types(&self, app: Answer<i32>) {
        self.on().typing = app;
    }

    /// A password field has the keys, or no longer.
    pub fn type_in_secret(&self, secret: bool) {
        self.on().types_in_secret = secret;
    }

    /// Over the others.
    pub fn open_window(&self, id: u32, pid: i32, area: Rect) {
        self.open(id, pid, area, 0);
    }

    /// Over all ordinary ones: a menu, the Dock.
    pub fn float_window(&self, id: u32, pid: i32, area: Rect) {
        self.open(id, pid, area, 101);
    }

    /// The menu bar of a screen.
    pub fn show_menu_bar(&self, id: u32, area: Rect) {
        self.show(Window {
            id,
            pid: 1,
            owner: WINDOW_SERVER.into(),
            layer: MENU_BAR,
            area,
            alpha: 1.0,
        });
    }

    fn open(&self, id: u32, pid: i32, area: Rect, layer: i64) {
        self.show(Window {
            id,
            pid,
            owner: String::new(),
            layer,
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

    /// The ordinary windows of that app, behind those of all others.
    pub fn send_back(&self, pid: i32) {
        self.on()
            .windows
            .sort_by_key(|window| window.pid == pid && window.layer == 0);
    }

    /// Clicks go through that window.
    pub fn let_through(&self, id: u32) {
        self.on().see_through.insert(id);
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

    fn hit(&self, at: Point) -> Option<u32> {
        let on = self.on();
        let takes_it = |window: &&Window| window.area.contains(at) && !on.see_through.contains(&window.id);
        on.windows.iter().find(takes_it).map(|window| window.id)
    }

    /// Its menus and icons are where accessibility says.
    fn in_menu_bar(&self, at: Point) -> Option<i32> {
        let apps = self.on().elements.clone();
        let is_there = |app: &Handle| {
            let mut bars = ["AXMenuBar", "AXExtrasMenuBar"]
                .iter()
                .filter_map(|bar| app.element(bar));
            bars.any(|bar| bar.at(at).is_some())
        };
        apps.into_iter().find(|(_, app)| is_there(app)).map(|(pid, _)| pid)
    }

    fn apps(&self) -> Vec<App> {
        self.on().apps.clone()
    }

    fn front(&self) -> Option<App> {
        let on = self.on();
        on.apps.iter().find(|app| Some(app.pid) == on.front).cloned()
    }

    fn typing(&self) -> Answer<i32> {
        self.on().typing
    }

    fn types_in_secret(&self) -> bool {
        self.on().types_in_secret
    }

    fn process(&self, pid: i32) -> Option<Process> {
        let started = *self.on().starts.get(&pid)?;
        Some(Process { pid, started })
    }

    fn elements(&self, pid: i32) -> Handle {
        let known = self.on().elements.get(&pid).cloned();
        known.unwrap_or_else(|| FakeElement::new("AXApplication").of(pid))
    }
}
