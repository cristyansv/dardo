//! Does an order the way its mode allows, and leaves nothing down when it
//! cannot.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_lines::links::{is_link, link_error};
use freefall_lines::{Button, Deed};
use freefall_protocol::Mode;
use freefall_system::{Desk, Facts, Handle, OwnWindows, Point, Process};

use crate::brake::Ticket;
use crate::field::{self, Selection};
use crate::find;
use crate::order::{Action, Done, NO_PLACE, Order, Refusal, Scope, Target, Use};
use crate::places::{self, Place};
use crate::plan::{Event, Held, Input, Route, To, plan};
use crate::poster::Poster;
use crate::workspace::{Opening, Workspace};
use crate::{aim, chords};

const GUIDE: &str = "guide_mode: Guide never acts; point, circle or say instead";
const NO_APP: &str = "no_target_app";
const NOT_IN_FRONT: &str = "target_not_front: the shared app is not in front; keys would reach another app";
const LEFT_FRONT: &str = "target_changed: the shared app left the front while typing; stopped and released held keys";
const HELD_ELSEWHERE: &str = "target_changed";
const STOPPED: &str = "interrupted";
const NOT_ALLOWED: &str = "off_target_app";
const ONLY_AX: &str = "ax_focus_failed";
const NO_PICTURE: &str = "bad_command: copy came without a picture";

/// How long the app may take to come forward after a click.
const FORWARD: Duration = Duration::from_millis(500);
const LOOK: Duration = Duration::from_millis(20);

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const LARGEST_PICTURE: usize = 12 * 1024 * 1024;

pub struct Runner {
    desk: Arc<dyn Desk>,
    ours: OwnWindows,
    poster: Box<dyn Poster>,
    workspace: Box<dyn Workspace>,
    held: Held,
    /// The app behind the others that the last line went to. The next one
    /// goes there too when it does not say where.
    app: Option<Process>,
    /// The field that the last click put the caret in.
    field: Option<Handle>,
    /// For the next line only.
    selection: Option<Selection>,
}

impl Runner {
    pub fn new(
        desk: Arc<dyn Desk>,
        ours: OwnWindows,
        poster: Box<dyn Poster>,
        workspace: Box<dyn Workspace>,
    ) -> Runner {
        Runner {
            desk,
            ours,
            poster,
            workspace,
            held: Held::default(),
            app: None,
            field: None,
            selection: None,
        }
    }

    pub fn run(&mut self, order: &Order, scope: &Scope, ticket: &Ticket) -> Result<Done, Refusal> {
        let selection = self.selection.take();
        let done = match order {
            _ if scope.mode == Mode::Guide => Err(Refusal::new(GUIDE)),
            _ if !ticket.holds() => Err(Refusal::new(STOPPED)),
            Order::Act(action) => self.act(action, scope, selection, ticket),
            Order::Use(it) => self.use_element(it, scope, selection, ticket),
            Order::Open(name) => self.open(name, scope),
            Order::Copy(png) => self.copy(png, scope.mode),
        };
        if done.is_err() {
            self.let_go();
        }
        done
    }

    pub fn held(&self) -> Vec<String> {
        self.held.names()
    }

    /// Where the next keys go when nothing comes to the front.
    pub fn app(&self) -> Option<Process> {
        self.app
    }

    /// Everything goes up where it went down. The names of what did.
    pub fn let_go(&mut self) -> Vec<String> {
        self.selection = None;
        let held = std::mem::take(&mut self.held);
        for event in held.let_go() {
            // The others go up also when one does not.
            let _ = self
                .poster
                .post(&event, held.way(&event.input, Route::all(To::Nowhere)));
        }
        held.names()
    }

    fn act(
        &mut self,
        action: &Action,
        scope: &Scope,
        selection: Option<Selection>,
        ticket: &Ticket,
    ) -> Result<Done, Refusal> {
        let app = scope.app.as_ref();
        if scope.mode == Mode::Background {
            return self.act_behind(action, app, selection, ticket);
        }
        let events = self.plan(action);
        let only = app.filter(|app| app.alone);
        chords::check(&events, &self.held, only.is_some())?;
        match only {
            _ if scope.mode == Mode::DryRun => self.send(&events, Route::all(To::Nowhere), None, ticket),
            None => self.send(&events, Route::all(To::System), None, ticket),
            Some(app) => {
                let process = self.process_of(app).ok_or_else(no_app)?;
                aim::check(
                    &*self.desk,
                    &self.ours.now(),
                    &app.name,
                    process.pid,
                    &aim::presses(&events),
                )?;
                self.send(&events, only_keys(process), Some(process), ticket)
            }
        }
    }

    /// In an app that stays where it is: the app does it when it is asked to,
    /// else it gets events that only it sees.
    fn act_behind(
        &mut self,
        action: &Action,
        app: Option<&Target>,
        selection: Option<Selection>,
        ticket: &Ticket,
    ) -> Result<Done, Refusal> {
        let process = self.app_behind(app, action.place()).ok_or_else(no_app)?;
        self.app = Some(process);
        let root = self.desk.elements(process.pid);
        let at = Instant::now();
        if let (Some(selection), Action::Type(text)) = (selection, action) {
            let replaced = selection.replace(&root, None, text, ticket);
            return replaced.map(|()| Done::since(at)).map_err(|refused| refused.since(at));
        }
        if self.held.is_empty() && self.ask(&root, action, ticket)? {
            return Ok(Done::since(at));
        }
        let events = self.plan(action);
        chords::check(&events, &self.held, true)?;
        self.send(&events, Route::all(To::Process(process.pid)), None, ticket)
    }

    /// Through accessibility. Whether the app did it: when not, nothing
    /// happened yet.
    fn ask(&mut self, app: &Handle, action: &Action, ticket: &Ticket) -> Result<bool, Refusal> {
        Ok(match action {
            Action::Click {
                at,
                button: Button::Left,
                count: 1,
            } => match app.under(*at).and_then(find::target_of) {
                Some(find::Target::Field(field)) => self.focus(&field),
                Some(find::Target::Control(control)) => control.perform("AXPress"),
                None => false,
            },
            Action::Type(text) => {
                let field = self.field_of(app);
                field.is_some_and(|field| field::insert(&field, text, ticket))
            }
            Action::Press(keys) if field::is_select_all(keys) => match field::open_field(app) {
                Some(field) => {
                    self.selection = Some(Selection::all(field)?);
                    true
                }
                None => false,
            },
            Action::Press(keys) => {
                let means = match keys[..] {
                    ["return"] => "AXConfirm",
                    ["escape"] => "AXCancel",
                    _ => return Ok(false),
                };
                app.focused()
                    .is_some_and(|element| element.can(means) && element.perform(means))
            }
            _ => false,
        })
    }

    fn use_element(
        &mut self,
        it: &Use,
        scope: &Scope,
        selection: Option<Selection>,
        ticket: &Ticket,
    ) -> Result<Done, Refusal> {
        let app = scope.app.as_ref();
        let process = app.and_then(|app| self.process_of(app)).ok_or_else(no_app)?;
        if it.element.pid() != process.pid {
            return Err(Refusal::new("off_target_element"));
        }
        let now = find::unchanged(&it.element, &it.as_it_was)?;
        if !now.enabled && it.deed != Deed::Focus {
            return Err(Refusal::new("element_disabled"));
        }
        let at = Instant::now();
        if scope.mode == Mode::DryRun {
            return Ok(Done::since(at));
        }
        let used = self.use_in(process, it, &now, scope, selection, ticket);
        used.map(|()| Done::since(at)).map_err(|refused| refused.since(at))
    }

    fn use_in(
        &mut self,
        process: Process,
        it: &Use,
        now: &Facts,
        scope: &Scope,
        selection: Option<Selection>,
        ticket: &Ticket,
    ) -> Result<(), Refusal> {
        let root = self.desk.elements(process.pid);
        if let (Some(selection), Deed::Type(text)) = (selection, &it.deed) {
            return selection.replace(&root, Some(&it.element), text, ticket);
        }
        // With a key held, it is a click of another kind.
        let may_ask = self.held.is_empty();
        let is_done = may_ask
            && match it.deed {
                Deed::Press if !now.takes_text() => it.element.can("AXPress") && it.element.perform("AXPress"),
                _ => self.focus(&it.element),
            };
        if !is_done {
            self.click_on(it, now, scope, ticket)?;
        }
        let Deed::Type(text) = &it.deed else { return Ok(()) };
        // A click puts the caret where the app wants it. Without one, the app
        // can still be on its way there from another field.
        let field = if is_done {
            Some(it.element.clone())
        } else {
            self.field_of(&root)
        };
        if may_ask && field.is_some_and(|field| field::insert(&field, text, ticket)) {
            return Ok(());
        }
        if scope.mode == Mode::Drive && !self.is_front(process) {
            if is_done {
                self.click_on(it, now, scope, ticket)?;
            }
            if !self.comes_forward(process, ticket) {
                return Err(Refusal::new("off_target_element"));
            }
        }
        let events = self.plan(&Action::Type(text.clone()));
        let is_alone = scope.app.as_ref().is_some_and(|app| app.alone);
        let (route, front) = match scope.mode {
            Mode::Drive if is_alone => (only_keys(process), Some(process)),
            Mode::Drive => (Route::all(To::System), None),
            _ => (Route::all(To::Process(process.pid)), None),
        };
        chords::check(&events, &self.held, route.keys != To::System)?;
        self.send(&events, route, front, ticket).map(drop)
    }

    /// For an element that does not do it when it is asked to.
    fn click_on(&mut self, it: &Use, now: &Facts, scope: &Scope, ticket: &Ticket) -> Result<(), Refusal> {
        if it.only_ax {
            return Err(Refusal::new(ONLY_AX));
        }
        let center = now.area.map(|area| area.center());
        let at = center
            .filter(|at| it.seen.contains(*at))
            .ok_or_else(|| Refusal::new(NO_PLACE))?;
        let (button, count) = (Button::Left, 1);
        self.act(&Action::Click { at, button, count }, scope, None, ticket)
            .map(drop)
    }

    fn focus(&mut self, field: &Handle) -> bool {
        let is_set = field.focus();
        if is_set {
            self.field = Some(field.clone());
        }
        is_set
    }

    /// The one with the caret, else the one that the last click was on.
    fn field_of(&self, app: &Handle) -> Option<Handle> {
        let fields = [app.focused(), self.field.clone()].into_iter().flatten();
        let takes_text = |field: &Handle| field.facts().is_some_and(|facts| facts.takes_text());
        fields.filter(|field| field.pid() == app.pid()).find(takes_text)
    }

    fn open(&mut self, name: &str, scope: &Scope) -> Result<Done, Refusal> {
        let opening = self.resolve(name, scope.app.as_ref())?;
        let mut done = Done::since(Instant::now());
        if scope.mode == Mode::DryRun {
            return Ok(done);
        }
        let is_drive = scope.mode == Mode::Drive;
        let opened = self.workspace.open(&opening, is_drive)?;
        match opening {
            Opening::Place(Place::App(_)) if is_drive => done.opened = Some(opened.name),
            // A folder is shown, and nobody types into it.
            Opening::Place(Place::Folder(_)) => {}
            // It stays behind, so nothing else says where the next keys go.
            _ if !is_drive => self.app = self.desk.process(opened.pid),
            _ => {}
        }
        Ok(done)
    }

    /// With an app to act in, only that app opens, and links in it.
    fn resolve(&self, name: &str, app: Option<&Target>) -> Result<Opening, Refusal> {
        let not_allowed = || Refusal::new(NOT_ALLOWED);
        if is_link(name) {
            if let Some(error) = link_error(name) {
                return Err(Refusal::new(error));
            }
            let is_mail = name.trim_start().to_lowercase().starts_with("mailto:");
            let with = match app {
                None => None,
                Some(app) => {
                    let path = self
                        .running(app)
                        .filter(|path| !is_mail && self.workspace.is_browser(path));
                    Some(path.ok_or_else(not_allowed)?)
                }
            };
            let url = name.into();
            return Ok(Opening::Link { url, with });
        }
        let place = self
            .workspace
            .find(name)
            .ok_or_else(|| Refusal::new("open_not_found"))?;
        let is_allowed = match (&place, app) {
            (_, None) => true,
            (Place::App(path), Some(app)) => self.is_that(path, app),
            (Place::Folder(_), Some(_)) => false,
        };
        is_allowed.then_some(Opening::Place(place)).ok_or_else(not_allowed)
    }

    /// Where the app to act in runs from.
    fn running(&self, app: &Target) -> Option<std::path::PathBuf> {
        let process = self.process_of(app)?;
        let mut apps = self.desk.apps().into_iter();
        apps.find(|app| app.pid == process.pid)?.path
    }

    fn is_that(&self, path: &Path, app: &Target) -> bool {
        let is_its_name = |name: String| name.to_lowercase() == app.name.to_lowercase();
        self.running(app).is_some_and(|running| places::is_same(&running, path))
            || is_its_name(places::plain_name(path))
            || self.workspace.bundle_id(path).is_some_and(is_its_name)
    }

    fn copy(&self, png: &[u8], mode: Mode) -> Result<Done, Refusal> {
        if !png.starts_with(PNG) || png.len() > LARGEST_PICTURE {
            return Err(Refusal::new(NO_PICTURE));
        }
        let at = Instant::now();
        let is_copied = mode == Mode::DryRun || self.workspace.copy(png);
        is_copied
            .then(|| Done::since(at))
            .ok_or_else(|| Refusal::new("copy_failed"))
    }

    fn plan(&self, action: &Action) -> Vec<Event> {
        // Where the last event left it. The Mac takes a moment to say so.
        let pointer = self.held.pointer().unwrap_or_else(|| self.desk.pointer());
        plan(action, &self.held, pointer)
    }

    /// `front`: the app that has to be in front before anything is typed, and
    /// stay there.
    fn send(
        &mut self,
        events: &[Event],
        route: Route,
        front: Option<Process>,
        ticket: &Ticket,
    ) -> Result<Done, Refusal> {
        if self.held.is_elsewhere(route) {
            return Err(Refusal::new(HELD_ELSEWHERE));
        }
        let types = events.iter().any(|event| event.input.is_typed());
        if types && front.is_some_and(|app| !self.comes_forward(app, ticket)) {
            return Err(Refusal::new(NOT_IN_FRONT));
        }
        let at = Instant::now();
        for event in events {
            let sent = self.send_one(event, route, front, ticket);
            sent.map_err(|refused| refused.since(at))?;
        }
        Ok(Done::since(at))
    }

    fn send_one(
        &mut self,
        event: &Event,
        route: Route,
        front: Option<Process>,
        ticket: &Ticket,
    ) -> Result<(), Refusal> {
        let goes_on = match event.input {
            Input::Rest(time) => ticket.rest(time),
            _ => ticket.holds(),
        };
        if !goes_on {
            return Err(Refusal::new(STOPPED));
        }
        if event.input.is_typed() && front.is_some_and(|app| !self.is_front(app)) {
            return Err(Refusal::new(LEFT_FRONT));
        }
        let to = self.held.way(&event.input, route);
        self.poster.post(event, to)?;
        self.held.note(&event.input, to);
        Ok(())
    }

    fn is_front(&self, app: Process) -> bool {
        self.desk.front().is_some_and(|front| front.pid == app.pid) && self.is_running(app)
    }

    fn comes_forward(&self, app: Process, ticket: &Ticket) -> bool {
        let until = Instant::now() + FORWARD;
        loop {
            if self.is_front(app) {
                return true;
            }
            if Instant::now() >= until || !ticket.rest(LOOK) {
                return false;
            }
        }
    }

    fn is_running(&self, app: Process) -> bool {
        self.desk.process(app.pid) == Some(app)
    }

    fn process_of(&self, app: &Target) -> Option<Process> {
        let by_name = || self.desk.process(self.desk.app(&app.name)?.pid);
        app.shared.or_else(by_name).filter(|process| self.is_running(*process))
    }

    /// The app that a line is for when nothing comes to the front.
    fn app_behind(&self, app: Option<&Target>, place: Option<Point>) -> Option<Process> {
        if let Some(app) = app {
            return self.process_of(app);
        }
        let own = std::process::id() as i32;
        let there = place.and_then(|place| self.desk.app_at(place, own));
        let there = there.and_then(|pid| self.desk.process(pid));
        let last = || self.app.filter(|app| self.is_running(*app));
        let front = || {
            let front = self.desk.front().filter(|front| front.pid != own)?;
            self.desk.process(front.pid)
        };
        there.or_else(last).or_else(front)
    }
}

/// Clicks are where the user sees them. Keys are for the app only.
fn only_keys(app: Process) -> Route {
    Route {
        mouse: To::System,
        keys: To::Process(app.pid),
    }
}

fn no_app() -> Refusal {
    Refusal::new(NO_APP)
}

#[cfg(test)]
mod tests {
    use freefall_lines::keys::Key;
    use freefall_system::testing::{FakeDesk, FakeElement};
    use freefall_system::{Attribute, Rect};

    use super::*;
    use crate::brake::Brake;
    use crate::testing::{FakePoster, FakeWorkspace};

    /// Its window is at 100, 100 and of 400 x 300.
    const NOTES: i32 = 500;
    const CHAT: i32 = 600;
    const INSIDE: Point = Point::new(150.0, 150.0);
    const OUTSIDE: Point = Point::new(50.0, 50.0);

    struct World {
        desk: Arc<FakeDesk>,
        sent: FakePoster,
        mac: FakeWorkspace,
        runner: Runner,
        brake: Brake,
    }

    /// Notes is in front, with a window. Chat runs behind it.
    fn world() -> World {
        let desk = Arc::new(FakeDesk::new());
        desk.open_app(CHAT, "Chat", "org.example.chat");
        desk.open_app(NOTES, "Notes", "org.example.notes");
        desk.open_window(1, NOTES, Rect::new(100.0, 100.0, 400.0, 300.0));
        let (sent, mac) = (FakePoster::default(), FakeWorkspace::default());
        let runner = Runner::new(
            desk.clone(),
            OwnWindows::default(),
            Box::new(sent.clone()),
            Box::new(mac.clone()),
        );
        World {
            desk,
            sent,
            mac,
            runner,
            brake: Brake::default(),
        }
    }

    impl World {
        fn run(&mut self, order: Order, scope: &Scope) -> Result<Done, Refusal> {
            self.runner.run(&order, scope, &self.brake.ticket())
        }

        fn act(&mut self, action: Action, scope: &Scope) -> Result<Done, &'static str> {
            code(self.run(Order::Act(action), scope))
        }

        fn open(&mut self, name: &str, scope: &Scope) -> Result<Done, &'static str> {
            code(self.run(Order::Open(name.into()), scope))
        }

        /// Notes with this in its window, the last one with the caret.
        fn show(&self, elements: &[Arc<FakeElement>]) {
            let app = FakeElement::new("AXApplication").placed(Rect::new(0.0, 0.0, 1440.0, 900.0));
            let caret: Handle = elements.last().unwrap().clone();
            let app = app.with("AXFocusedUIElement", Attribute::Element(caret));
            self.desk.describe(NOTES, app.around(elements).of(NOTES));
        }

        /// The keys that went out, and where.
        fn keys(&self) -> Vec<(Key, To)> {
            let sent = self.sent.sent().into_iter();
            let key = |(input, to)| match input {
                Input::KeyDown(key) => Some((key, to)),
                _ => None,
            };
            sent.filter_map(key).collect()
        }
    }

    /// Without what comes after the colon.
    fn code(done: Result<Done, Refusal>) -> Result<Done, &'static str> {
        done.map_err(|refused| match refused.error {
            std::borrow::Cow::Borrowed(error) => error.split(':').next().unwrap(),
            std::borrow::Cow::Owned(error) => error.split(':').next().unwrap().to_owned().leak(),
        })
    }

    fn everywhere(mode: Mode) -> Scope {
        Scope { mode, app: None }
    }

    /// Notes, and nothing else.
    fn only_notes(mode: Mode) -> Scope {
        let app = Some(Target {
            name: "Notes".into(),
            shared: None,
            alone: true,
        });
        Scope { mode, app }
    }

    fn click(at: Point) -> Action {
        let (button, count) = (Button::Left, 1);
        Action::Click { at, button, count }
    }

    fn text(text: &str) -> Action {
        Action::Type(text.into())
    }

    fn field() -> Arc<FakeElement> {
        let field = FakeElement::new("AXTextField").of(NOTES).holding("");
        field.placed(Rect::new(140.0, 140.0, 100.0, 20.0)).writing().taking(&[
            "AXFocused",
            "AXSelectedText",
            "AXSelectedTextRange",
            "AXValue",
        ])
    }

    fn button() -> Arc<FakeElement> {
        let button = FakeElement::new("AXButton")
            .of(NOTES)
            .titled("Send")
            .doing(&["AXPress"]);
        button.placed(Rect::new(140.0, 140.0, 100.0, 20.0))
    }

    fn use_of(element: &Arc<FakeElement>, deed: Deed) -> Use {
        let element: Handle = element.clone();
        Use {
            as_it_was: element.facts().unwrap(),
            element,
            deed,
            seen: Rect::new(0.0, 0.0, 1440.0, 900.0),
            only_ax: false,
        }
    }

    fn using(it: Use) -> Order {
        Order::Use(Box::new(it))
    }

    #[test]
    fn a_guide_never_acts() {
        let mut world = world();
        let button = button();
        for order in [
            Order::Act(click(INSIDE)),
            using(use_of(&button, Deed::Press)),
            Order::Open("Notes".into()),
            Order::Copy(PNG.into()),
        ] {
            assert_eq!(code(world.run(order, &everywhere(Mode::Guide))), Err("guide_mode"));
        }
        assert!(world.sent.sent().is_empty() && world.mac.opened().is_empty() && world.mac.copied().is_empty());
        assert!(button.done().is_empty());
    }

    #[test]
    fn a_dry_run_only_says_what_it_would_hold() {
        let mut world = world();
        let dry = everywhere(Mode::DryRun);
        for action in [click(OUTSIDE), text("hi"), Action::Hold("shift")] {
            assert!(world.act(action, &dry).is_ok());
        }
        let is_nowhere = |(_, to): &(Input, To)| *to == To::Nowhere;
        assert!(world.sent.sent().iter().all(is_nowhere));
        assert_eq!(world.runner.held(), ["shift"]);
        assert_eq!(
            world.act(Action::Press(vec!["cmd", "shift", "q"]), &dry),
            Err("bad_command")
        );
        assert!(world.runner.held().is_empty());
        let button = button();
        assert!(
            world
                .run(using(use_of(&button, Deed::Press)), &only_notes(Mode::DryRun))
                .is_ok()
        );
        assert!(world.run(Order::Copy(PNG.into()), &dry).is_ok());
        assert!(button.done().is_empty() && world.mac.copied().is_empty());
    }

    #[test]
    fn on_the_whole_screen_everything_goes_to_the_mac() {
        let mut world = world();
        let drive = everywhere(Mode::Drive);
        world.desk.bring_forward(CHAT);
        for action in [click(OUTSIDE), text("hi"), Action::Press(vec!["cmd", "space"])] {
            assert!(world.act(action, &drive).is_ok());
        }
        let sent = world.sent.sent();
        assert_eq!(sent.len(), 8);
        assert!(sent.iter().all(|(_, to)| *to == To::System));
    }

    #[test]
    fn with_one_app_no_press_lands_outside_of_it() {
        let mut world = world();
        let drive = only_notes(Mode::Drive);
        let (from, to) = (INSIDE, OUTSIDE);
        for action in [
            click(OUTSIDE),
            Action::Drag { from, to },
            Action::Drag { from: to, to: from },
            Action::Scroll {
                at: OUTSIDE,
                across: 0,
                down: -3,
            },
        ] {
            assert_eq!(world.act(action, &drive), Err("off_target_window"));
            assert!(world.sent.sent().is_empty());
        }
        world.desk.open_window(2, CHAT, Rect::new(140.0, 140.0, 50.0, 50.0));
        let refused = world.run(Order::Act(click(INSIDE)), &drive).unwrap_err();
        assert_eq!(refused.note.as_deref(), Some("Blocked by Chat"));
        assert!(world.act(click(Point::new(300.0, 300.0)), &drive).is_ok());
        assert!(world.act(Action::Move(OUTSIDE), &drive).is_ok(), "it presses nothing");
    }

    #[test]
    fn a_button_that_cannot_go_up_there_goes_back() {
        let mut world = world();
        let drive = only_notes(Mode::Drive);
        for action in [
            Action::Move(INSIDE),
            Action::HoldMouse(Button::Left),
            Action::Move(OUTSIDE),
        ] {
            assert!(world.act(action, &drive).is_ok());
        }
        world.sent.sent();
        assert_eq!(world.act(Action::ReleaseMouse, &drive), Err("off_target_window"));
        let (button, count) = (Button::Left, 1);
        let back = [
            Input::Drag(button, INSIDE),
            Input::Up {
                button,
                at: INSIDE,
                count,
            },
        ];
        assert_eq!(world.sent.sent(), back.map(|input| (input, To::System)));
        assert!(world.runner.held().is_empty());
    }

    #[test]
    fn with_one_app_the_keys_go_to_it_alone() {
        let mut world = world();
        let drive = only_notes(Mode::Drive);
        assert!(world.act(Action::Press(vec!["cmd", "c"]), &drive).is_ok());
        assert_eq!(world.keys(), [("cmd", To::Process(NOTES)), ("c", To::Process(NOTES))]);
        assert_eq!(
            world.act(Action::Press(vec!["cmd", "space"]), &drive),
            Err("bad_command")
        );
        assert!(world.sent.sent().is_empty());
    }

    #[test]
    fn nothing_is_typed_while_the_app_is_not_in_front() {
        let mut world = world();
        let drive = only_notes(Mode::Drive);
        assert!(world.act(Action::Hold("shift"), &drive).is_ok());
        world.desk.bring_forward(CHAT);
        world.sent.sent();
        assert_eq!(world.act(text("hi"), &drive), Err("target_not_front"));
        assert_eq!(world.sent.sent(), [(Input::KeyUp("shift"), To::Process(NOTES))]);
        assert!(
            world.act(click(INSIDE), &drive).is_ok(),
            "a click is what brings it there"
        );
    }

    #[test]
    fn a_click_may_still_be_bringing_it_forward() {
        let mut world = world();
        world.desk.bring_forward(CHAT);
        let desk = world.desk.clone();
        let click = std::thread::spawn(move || {
            std::thread::sleep(LOOK);
            desk.bring_forward(NOTES);
        });
        assert!(world.act(text("hi"), &only_notes(Mode::Drive)).is_ok());
        click.join().unwrap();
    }

    #[test]
    fn typing_stops_when_the_app_leaves_the_front() {
        let mut world = world();
        let desk = world.desk.clone();
        world.sent.after(2, move || desk.bring_forward(CHAT));
        let long = Order::Act(text(&"a".repeat(90)));
        let refused = world.run(long, &only_notes(Mode::Drive)).unwrap_err();
        assert_eq!(refused.error, LEFT_FRONT);
        assert!(refused.at.is_some(), "some of it is there");
        assert_eq!(world.sent.sent().len(), 2);
    }

    #[test]
    fn what_was_held_when_the_app_left_goes_up_in_it() {
        let mut world = world();
        let desk = world.desk.clone();
        world.sent.after(1, move || desk.bring_forward(CHAT));
        let keys = Action::Press(vec!["cmd", "c"]);
        assert_eq!(world.act(keys, &only_notes(Mode::Drive)), Err("target_changed"));
        let sent = [Input::KeyDown("cmd"), Input::KeyUp("cmd")];
        assert_eq!(world.sent.sent(), sent.map(|input| (input, To::Process(NOTES))));
    }

    #[test]
    fn an_app_that_was_quit_or_started_again_gets_nothing() {
        let mut world = world();
        let mut drive = only_notes(Mode::Drive);
        let app = drive.app.as_mut().unwrap();
        app.shared = Some(Process { pid: NOTES, started: 0 });
        assert_eq!(world.act(text("hi"), &drive), Err("no_target_app"));
        world.desk.quit(NOTES);
        assert_eq!(world.act(text("hi"), &only_notes(Mode::Drive)), Err("no_target_app"));
        assert!(world.sent.sent().is_empty());
    }

    #[test]
    fn what_the_mac_does_not_take_leaves_nothing_down() {
        let mut world = world();
        world.sent.take_only(1);
        let refused = world.act(Action::Press(vec!["cmd", "c"]), &everywhere(Mode::Drive));
        assert_eq!(refused, Err("no room"));
        assert!(world.runner.held().is_empty());
    }

    #[test]
    fn a_pulled_brake_stops_between_two_events() {
        let mut world = world();
        let (drive, brake) = (everywhere(Mode::Drive), world.brake.clone());
        world.sent.after(4, move || brake.pull());
        let (from, to) = (INSIDE, OUTSIDE);
        let start = Instant::now();
        assert_eq!(world.act(Action::Drag { from, to }, &drive), Err("interrupted"));
        assert!(start.elapsed() < Duration::from_millis(140));
        let sent = world.sent.sent();
        let (button, count) = (Button::Left, 1);
        assert_eq!(sent.len(), 6);
        assert_eq!(
            sent[5].0,
            Input::Up {
                button,
                at: from,
                count
            },
            "back where it went down"
        );
    }

    #[test]
    fn an_order_from_before_a_stop_does_nothing() {
        let mut world = world();
        world.mac.knows("notes", Place::App("/Applications/Notes.app".into()));
        let button = button();
        let before = world.brake.ticket();
        world.brake.pull();
        for order in [
            Order::Act(click(INSIDE)),
            Order::Open("Notes".into()),
            Order::Copy(PNG.into()),
            using(use_of(&button, Deed::Press)),
        ] {
            let refused = world.runner.run(&order, &only_notes(Mode::Drive), &before);
            assert_eq!(code(refused), Err("interrupted"));
        }
        assert!(world.sent.sent().is_empty() && button.done().is_empty());
        assert!(world.mac.opened().is_empty() && world.mac.copied().is_empty());
    }

    #[test]
    fn behind_the_others_an_app_is_asked_first() {
        let mut world = world();
        let behind = everywhere(Mode::Background);
        let button = button();
        world.show(std::slice::from_ref(&button));
        assert!(world.act(click(INSIDE), &behind).is_ok());
        assert_eq!(button.done(), ["AXPress"]);
        assert!(world.sent.sent().is_empty());
        for (button_, count) in [(Button::Right, 1), (Button::Left, 2)] {
            let at = INSIDE;
            let click = Action::Click {
                at,
                button: button_,
                count,
            };
            assert!(world.act(click, &behind).is_ok());
            let sent = world.sent.sent();
            assert!(!sent.is_empty() && sent.iter().all(|(_, to)| *to == To::Process(NOTES)));
        }
        assert!(world.act(Action::Hold("shift"), &behind).is_ok());
        assert!(world.act(click(INSIDE), &behind).is_ok());
        assert_eq!(button.done().len(), 1, "with shift it is another kind of click");
        let notes = only_notes(Mode::Background);
        assert!(world.run(using(use_of(&button, Deed::Press)), &notes).is_ok());
        assert_eq!(button.done().len(), 1, "also when the line names the button");
    }

    #[test]
    fn behind_the_others_no_shortcut_of_the_mac_is_sent() {
        let mut world = world();
        for keys in [vec!["cmd", "space"], vec!["cmd", "shift", "q"]] {
            assert_eq!(
                world.act(Action::Press(keys), &everywhere(Mode::Background)),
                Err("bad_command")
            );
        }
        assert!(world.sent.sent().is_empty());
    }

    #[test]
    fn behind_the_others_text_goes_into_the_field_with_the_caret() {
        let mut world = world();
        let behind = everywhere(Mode::Background);
        let field = field();
        world.show(std::slice::from_ref(&field));
        assert!(world.act(click(INSIDE), &behind).is_ok());
        assert!(world.act(text("hi"), &behind).is_ok());
        let handle: Handle = field.clone();
        assert_eq!(handle.value().as_deref(), Some("hi"));
        assert!(world.act(Action::Press(vec!["cmd", "a"]), &behind).is_ok());
        assert!(world.act(text("bye"), &behind).is_ok());
        assert_eq!(handle.value().as_deref(), Some("bye"));
        assert!(world.sent.sent().is_empty());
        assert!(world.act(Action::Press(vec!["cmd", "a"]), &behind).is_ok());
        let _ = field.clone().holding("of the user");
        assert_eq!(
            world.act(text("!"), &behind),
            Err("stale_target"),
            "not what was selected"
        );
        assert!(world.act(Action::Press(vec!["cmd", "a"]), &behind).is_ok());
        assert!(world.act(Action::Press(vec!["tab"]), &behind).is_ok());
        let _ = field.clone().holding("of the user again");
        assert!(world.act(text("!"), &behind).is_ok(), "it was for the next line only");
        assert!(world.act(Action::Press(vec!["cmd", "a"]), &behind).is_ok());
        world.runner.let_go();
        let _ = field.holding("of the user, once more");
        assert!(world.act(text("!"), &behind).is_ok(), "a stop drops it too");
    }

    #[test]
    fn a_field_of_one_app_takes_no_text_for_another() {
        let mut world = world();
        let behind = everywhere(Mode::Background);
        let field = field();
        world.show(std::slice::from_ref(&field));
        assert!(world.act(click(INSIDE), &behind).is_ok());
        world.desk.open_window(2, CHAT, Rect::new(0.0, 0.0, 90.0, 90.0));
        assert!(world.act(Action::Move(OUTSIDE), &behind).is_ok());
        world.sent.sent();
        assert!(world.act(text("hi"), &behind).is_ok());
        assert_eq!(world.sent.sent(), [(Input::Text("hi".into()), To::Process(CHAT))]);
        let field: Handle = field;
        assert_eq!(field.value().as_deref(), Some(""));
    }

    #[test]
    fn return_and_escape_are_what_the_app_calls_them() {
        let mut world = world();
        let behind = everywhere(Mode::Background);
        let field = field().doing(&["AXConfirm"]);
        world.show(std::slice::from_ref(&field));
        assert!(world.act(Action::Press(vec!["return"]), &behind).is_ok());
        assert_eq!(field.done(), ["AXConfirm"]);
        assert!(world.keys().is_empty());
        assert!(world.act(Action::Press(vec!["escape"]), &behind).is_ok());
        assert_eq!(world.keys(), [("escape", To::Process(NOTES))]);
    }

    #[test]
    fn keys_go_where_the_last_line_went() {
        let mut world = world();
        let behind = everywhere(Mode::Background);
        let tab = || Action::Press(vec!["tab"]);
        world.desk.bring_forward(CHAT);
        assert!(world.act(tab(), &behind).is_ok());
        assert_eq!(
            world.keys(),
            [("tab", To::Process(CHAT))],
            "at first in the one in front"
        );
        assert!(world.act(Action::Move(INSIDE), &behind).is_ok());
        world.sent.sent();
        assert!(world.act(tab(), &behind).is_ok());
        assert_eq!(world.keys(), [("tab", To::Process(NOTES))]);
        world.desk.quit(NOTES);
        assert!(world.act(tab(), &behind).is_ok());
        assert_eq!(world.keys(), [("tab", To::Process(CHAT))]);
        world.desk.quit(CHAT);
        assert_eq!(world.act(tab(), &behind), Err("no_target_app"));
    }

    #[test]
    fn what_is_held_in_one_app_never_reaches_another() {
        let mut world = world();
        let behind = everywhere(Mode::Background);
        world.desk.open_window(2, CHAT, Rect::new(0.0, 0.0, 90.0, 90.0));
        assert!(world.act(Action::Move(INSIDE), &behind).is_ok());
        assert!(world.act(Action::Hold("shift"), &behind).is_ok());
        world.sent.sent();
        assert_eq!(world.act(click(OUTSIDE), &behind), Err("target_changed"));
        assert_eq!(world.sent.sent(), [(Input::KeyUp("shift"), To::Process(NOTES))]);
    }

    #[test]
    fn an_element_is_used_by_asking_its_app() {
        let mut world = world();
        let (button, field) = (button(), field());
        world.show(&[button.clone(), field.clone()]);
        for mode in [Mode::Drive, Mode::Background] {
            let notes = only_notes(mode);
            assert!(world.run(using(use_of(&button, Deed::Press)), &notes).is_ok());
            assert!(
                world
                    .run(using(use_of(&field, Deed::Type("hi".into()))), &notes)
                    .is_ok()
            );
            assert!(world.run(using(use_of(&field, Deed::Press)), &notes).is_ok());
        }
        assert_eq!(button.done(), ["AXPress", "AXPress"]);
        let field: Handle = field;
        assert_eq!(field.value().as_deref(), Some("hihi"));
        assert!(world.sent.sent().is_empty());
    }

    /// The caret takes a moment to get there, and is in another field until
    /// then.
    #[test]
    fn text_for_an_element_goes_into_no_other() {
        let mut world = world();
        let (wanted, other) = (field(), field());
        world.show(&[wanted.clone(), other.clone()]);
        let order = using(use_of(&wanted, Deed::Type("hi".into())));
        assert!(world.run(order, &only_notes(Mode::Background)).is_ok());
        let (wanted, other): (Handle, Handle) = (wanted, other);
        assert_eq!([wanted.value().unwrap(), other.value().unwrap()], ["hi", ""]);
    }

    #[test]
    fn an_element_that_is_not_as_it_was_is_left_alone() {
        let mut world = world();
        let notes = only_notes(Mode::Background);
        let button = button();
        let order = using(use_of(&button, Deed::Press));
        let _ = button.clone().titled("Delete");
        assert_eq!(code(world.run(order, &notes)), Err("stale_target"));
        let _ = button.clone().with("AXEnabled", Attribute::Flag(false));
        assert_eq!(
            code(world.run(using(use_of(&button, Deed::Press)), &notes)),
            Err("element_disabled")
        );
        let other = button.clone().of(CHAT);
        assert_eq!(
            code(world.run(using(use_of(&other, Deed::Press)), &notes)),
            Err("off_target_element")
        );
        let order = using(use_of(&other, Deed::Press));
        assert_eq!(code(world.run(order, &everywhere(Mode::Drive))), Err("no_target_app"));
        assert!(button.done().is_empty() && world.sent.sent().is_empty());
    }

    #[test]
    fn one_that_does_not_answer_is_clicked_in_its_middle() {
        let mut world = world();
        let notes = only_notes(Mode::Drive);
        let plain = FakeElement::new("AXGroup").of(NOTES);
        let plain = plain.placed(Rect::new(140.0, 140.0, 100.0, 20.0));
        let mut it = use_of(&plain, Deed::Press);
        assert!(world.run(using(it.clone()), &notes).is_ok());
        assert_eq!(
            world.sent.sent()[0],
            (Input::Move(Point::new(190.0, 150.0)), To::System)
        );
        it.seen = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(code(world.run(using(it.clone()), &notes)), Err("no_frame_mapping"));
        it.only_ax = true;
        assert_eq!(code(world.run(using(it), &notes)), Err("ax_focus_failed"));
        assert!(world.sent.sent().is_empty());
    }

    #[test]
    fn a_field_that_takes_only_keys_gets_them_when_its_app_is_in_front() {
        let mut world = world();
        let notes = only_notes(Mode::Drive);
        let field = FakeElement::new("AXTextArea").of(NOTES).taking(&["AXFocused"]);
        let field = field.placed(Rect::new(140.0, 140.0, 100.0, 20.0));
        let it = use_of(&field, Deed::Type("hi".into()));
        assert!(world.run(using(it.clone()), &notes).is_ok());
        assert_eq!(world.sent.sent(), [(Input::Text("hi".into()), To::Process(NOTES))]);
        world.desk.bring_forward(CHAT);
        let desk = world.desk.clone();
        world.sent.after(3, move || desk.bring_forward(NOTES));
        assert!(world.run(using(it.clone()), &notes).is_ok());
        assert_eq!(world.sent.sent().len(), 4, "a click, and then the text");
        world.desk.bring_forward(CHAT);
        assert_eq!(code(world.run(using(it.clone()), &notes)), Err("off_target_element"));
        assert_eq!(world.sent.sent().len(), 3);
        let only_ax = true;
        assert_eq!(
            code(world.run(using(Use { only_ax, ..it.clone() }), &notes)),
            Err("ax_focus_failed")
        );
        assert!(world.sent.sent().is_empty());
        assert!(world.run(using(it), &only_notes(Mode::Background)).is_ok());
        assert_eq!(
            world.sent.sent(),
            [(Input::Text("hi".into()), To::Process(NOTES))],
            "it stays behind"
        );
    }

    #[test]
    fn an_app_opens_as_the_mode_says() {
        let mut world = world();
        world.mac.knows("chat", Place::App("/Applications/Chat.app".into()));
        world
            .mac
            .knows("downloads", Place::Folder("/Users/me/Downloads".into()));
        assert!(world.open("Chat", &everywhere(Mode::DryRun)).is_ok());
        assert!(world.mac.opened().is_empty());
        assert_eq!(world.open("Chat", &everywhere(Mode::Drive)), Err("open_failed"));
        world.mac.opens_in(CHAT, "Chat");
        assert_eq!(
            world.open("Chat", &everywhere(Mode::Drive)).unwrap().opened.as_deref(),
            Some("Chat")
        );
        assert_eq!(world.open("downloads", &everywhere(Mode::Drive)).unwrap().opened, None);
        assert!(world.open("Chat", &everywhere(Mode::Background)).is_ok());
        let front: Vec<bool> = world.mac.opened().into_iter().map(|(_, front)| front).collect();
        assert_eq!(front, [true, true, true, false]);
        assert_eq!(world.open("Nothing", &everywhere(Mode::Drive)), Err("open_not_found"));
        assert!(world.sent.sent().is_empty());
    }

    #[test]
    fn the_next_keys_go_to_what_opened_behind_the_others() {
        let mut world = world();
        let behind = everywhere(Mode::Background);
        world
            .mac
            .knows("downloads", Place::Folder("/Users/me/Downloads".into()));
        world.mac.opens_in(CHAT, "Chat");
        assert!(world.open("https://example.com", &behind).is_ok());
        world.mac.opens_in(700, "Finder");
        assert!(world.open("downloads", &behind).is_ok(), "nobody types into a folder");
        assert!(world.act(Action::Press(vec!["tab"]), &behind).is_ok());
        assert_eq!(world.keys(), [("tab", To::Process(CHAT))]);
    }

    #[test]
    fn with_one_app_only_that_app_opens_and_links_in_it() {
        let mut world = world();
        let notes = only_notes(Mode::Drive);
        world.mac.opens_in(NOTES, "Notes");
        for (name, path) in [("chat", "/Applications/Chat.app"), ("notes", "/Applications/Notes.app")] {
            world.mac.knows(name, Place::App(path.into()));
        }
        world
            .mac
            .knows("downloads", Place::Folder("/Users/me/Downloads".into()));
        assert_eq!(world.open("Chat", &notes), Err("off_target_app"));
        assert_eq!(world.open("downloads", &notes), Err("off_target_app"));
        assert_eq!(
            world.open("https://example.com", &notes),
            Err("off_target_app"),
            "it is no browser"
        );
        world.mac.browses_with("/Applications/Notes.app");
        assert_eq!(world.open("mailto:a@example.com", &notes), Err("off_target_app"));
        assert!(world.mac.opened().is_empty());
        assert!(world.open("Notes", &notes).is_ok());
        assert!(world.open("https://example.com", &notes).is_ok());
        let (url, with) = ("https://example.com".into(), Some("/Applications/Notes.app".into()));
        assert_eq!(world.mac.opened()[1].0, Opening::Link { url, with });
    }

    #[test]
    fn a_link_to_anything_but_a_page_or_a_draft_never_opens() {
        let mut world = world();
        for mode in [Mode::Drive, Mode::Background, Mode::DryRun] {
            for link in [
                "file:///etc/passwd",
                "javascript:alert(1)",
                "ssh://user@example.org",
                "shortcuts://run",
            ] {
                assert_eq!(
                    world.open(link, &everywhere(mode)),
                    Err("open_scheme_refused"),
                    "{link}"
                );
            }
            for link in [
                "https://user@example.com",
                "mailto:a@example.com?attach=b",
                "https://example.com/%00",
            ] {
                assert_eq!(world.open(link, &everywhere(mode)), Err("open_invalid_url"), "{link}");
            }
        }
        assert!(world.mac.opened().is_empty());
    }

    #[test]
    fn a_picture_goes_to_the_clipboard() {
        let mut world = world();
        let drive = everywhere(Mode::Drive);
        assert!(world.run(Order::Copy(PNG.into()), &drive).is_ok());
        assert_eq!(world.mac.copied(), [PNG]);
        let mut huge = PNG.to_vec();
        huge.resize(LARGEST_PICTURE + 1, 0);
        for bytes in [vec![], b"GIF89a".to_vec(), huge] {
            assert_eq!(code(world.run(Order::Copy(bytes), &drive)), Err("bad_command"));
        }
        assert!(world.mac.copied().is_empty());
    }
}
