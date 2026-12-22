//! What the brain should know about the Mac besides the picture.

use std::sync::Arc;

use freefall_eyes::{Scope, focus, typing};
use freefall_protocol::Mode;
use freefall_protocol::brain::{self, AxFocus, ClientState};
use freefall_system::{App, Desk, Point, Process, Window};

/// The brain takes no longer one.
const LONGEST_BUNDLE: usize = 255;

/// What the session knows by itself.
#[derive(Default)]
pub struct Known {
    /// Keys and buttons that are down.
    pub down: Vec<String>,
    /// Why no picture leaves, and since when.
    pub hides: Option<String>,
    pub drive: bool,
}

/// What gets the keys.
#[derive(Clone)]
pub struct Typing {
    /// The bundle id of its app.
    pub bundle: Option<String>,
    pub focus: AxFocus,
}

impl Typing {
    /// It asks accessibility, which may take a moment.
    pub fn find(desk: &Arc<dyn Desk>, scope: Scope) -> Option<Typing> {
        let pid = typing(desk, scope)?;
        let focus = focus(&desk.elements(pid))?;
        let is_it = |app: &App| app.pid == pid;
        let app = desk
            .front()
            .filter(is_it)
            .or_else(|| desk.apps().into_iter().find(is_it));
        Some(Typing {
            bundle: app.and_then(bundle),
            focus,
        })
    }
}

/// Where the agent works.
pub struct Work<'a> {
    pub mode: Mode,
    /// The only app it sees and works in.
    pub only_app: Option<&'a str>,
    /// The process whose windows the pictures show.
    pub shared: Option<Process>,
    /// The app behind the others that the last line went to.
    pub behind: Option<Process>,
}

impl Work<'_> {
    /// The only app that accessibility is asked about.
    pub fn app(&self, desk: &dyn Desk) -> Option<i32> {
        match self.only_app {
            Some(name) => self
                .shared
                .map(|shared| shared.pid)
                .or(desk.app(name).map(|app| app.pid)),
            None => desk.front().map(|app| app.pid),
        }
    }

    /// Whose keys its lines press. `None`: its app is not there. In Background
    /// they go to the app last worked in, else to whatever has the keys.
    pub fn scope(&self, desk: &dyn Desk) -> Option<Scope> {
        let behind = self.behind.filter(|_| self.mode == Mode::Background);
        match (self.only_app, behind) {
            (Some(_), _) => self.app(desk).map(Scope::App),
            (None, Some(behind)) => Some(Scope::App(behind.pid)),
            (None, None) => Some(Scope::Screen {
                front: desk.front().map(|app| app.pid),
            }),
        }
    }

    /// The app that takes a click there: that of the window on top, which over
    /// the ordinary ones is one of the app in front, such as a menu.
    pub fn app_at(&self, desk: &dyn Desk, place: Point) -> Option<i32> {
        let app = self.app(desk)?;
        if self.only_app.is_some() {
            return Some(app);
        }
        let own = std::process::id() as i32;
        let takes_clicks = |window: &Window| window.alpha > 0.0 && window.pid != own && window.area.contains(place);
        let mut windows = desk.windows().into_iter().filter(takes_clicks);
        let on_top = windows.find(|window| window.layer == 0 || window.pid == app);
        let app = on_top.map_or(app, |window| window.pid);
        (app != own).then_some(app)
    }

    pub fn report(&self, desk: &dyn Desk, typing: Option<Typing>, known: Known) -> ClientState {
        // The name of another app is nothing the brain may know.
        let front = desk
            .front()
            .filter(|front| self.only_app.is_none() || self.app(desk) == Some(front.pid));
        let (bundle, focus) = typing.map(|typing| (typing.bundle, typing.focus)).unzip();
        let pointer = desk.pointer();
        ClientState {
            held: known.down,
            frontmost_app: front.map(|front| front.name),
            frontmost_bundle: bundle.flatten(),
            pointer: brain::Point {
                x: pointer.x.round(),
                y: pointer.y.round(),
            },
            drive_consent: Some(known.drive),
            ax_focus: focus,
            frames_held: known.hides,
        }
    }
}

fn bundle(app: App) -> Option<String> {
    app.bundle.filter(|bundle| bundle.chars().count() <= LONGEST_BUNDLE)
}

#[cfg(test)]
mod tests {
    use freefall_system::testing::{FakeDesk, FakeElement};
    use freefall_system::{Attribute, Rect};

    use super::*;

    const EDITOR: i32 = 10;
    const CHAT: i32 = 11;

    fn process(pid: i32) -> Process {
        Process { pid, started: 1 }
    }

    /// The editor is in front of the chat.
    fn desk() -> FakeDesk {
        let desk = FakeDesk::new();
        desk.open_app(CHAT, "Chat", "org.example.chat");
        desk.open_app(EDITOR, "Editor", "org.example.editor");
        desk.point(Point::new(10.4, 20.6));
        desk
    }

    fn anywhere(mode: Mode) -> Work<'static> {
        Work {
            mode,
            only_app: None,
            shared: None,
            behind: None,
        }
    }

    fn front(work: &Work) -> Option<String> {
        work.report(&desk(), None, Known::default()).frontmost_app
    }

    /// The app with the keys, and its field.
    fn typing(desk: FakeDesk, work: &Work) -> Option<(String, String)> {
        let desk: Arc<dyn Desk> = Arc::new(desk);
        let typing = Typing::find(&desk, work.scope(&*desk)?)?;
        Some((typing.bundle?, typing.focus.title))
    }

    /// Each app has its caret in a field of its own.
    fn with_fields(desk: FakeDesk) -> FakeDesk {
        for app in desk.apps() {
            let field = FakeElement::new("AXTextField").titled(&format!("In {}", app.name));
            let root = FakeElement::new("AXApplication").of(app.pid);
            let root = root.with("AXFocusedUIElement", Attribute::Element(field));
            desk.describe(app.pid, root);
        }
        desk
    }

    #[test]
    fn the_brain_knows_what_is_in_front_and_what_is_down() {
        let focus = AxFocus {
            role: "AXTextField".into(),
            title: "Search".into(),
            context: None,
            after_cmd: Some("c_1".into()),
        };
        let known = Known {
            down: vec!["shift".into()],
            hides: Some("a password field".into()),
            drive: true,
        };
        let typing = Typing {
            bundle: Some("org.example.search".into()),
            focus: focus.clone(),
        };
        let report = anywhere(Mode::Drive).report(&desk(), Some(typing), known);
        assert_eq!(report.frontmost_app.as_deref(), Some("Editor"));
        assert_eq!(report.frontmost_bundle.as_deref(), Some("org.example.search"));
        assert_eq!((report.pointer.x, report.pointer.y), (10.0, 21.0));
        assert_eq!((report.held, report.ax_focus), (vec!["shift".to_string()], Some(focus)));
        assert_eq!(report.frames_held.as_deref(), Some("a password field"));
        assert_eq!(report.drive_consent, Some(true));
    }

    #[test]
    fn with_an_app_to_work_in_no_other_one_is_named() {
        let only = |name, shared| Work {
            only_app: Some(name),
            shared,
            ..anywhere(Mode::Drive)
        };
        assert_eq!(front(&only("Chat", None)), None);
        assert_eq!(front(&only("editor", None)).as_deref(), Some("Editor"));
        // Another program of that name is not the one in the pictures.
        assert_eq!(front(&only("Editor", Some(process(12)))), None);
        assert_eq!(only("Chat", None).app(&desk()), Some(CHAT));
        assert_eq!(only("Chat", Some(process(12))).app(&desk()), Some(12));
        assert_eq!(anywhere(Mode::Drive).app(&desk()), Some(EDITOR));
    }

    #[test]
    fn a_click_goes_to_the_app_of_the_window_on_top() {
        const DOCK: i32 = 12;
        let desk = desk();
        let area = |x| Rect::new(x, 0.0, 100.0, 100.0);
        desk.open_window(1, EDITOR, area(0.0));
        desk.open_window(2, CHAT, area(50.0));
        let app_at = |work: Work, x| work.app_at(&desk, Point::new(x, 50.0));
        let anywhere = || anywhere(Mode::Drive);
        assert_eq!(app_at(anywhere(), 75.0), Some(CHAT));
        assert_eq!(app_at(anywhere(), 25.0), Some(EDITOR));
        assert_eq!(app_at(anywhere(), 500.0), Some(EDITOR), "its menu bar has no window");
        desk.float_window(3, DOCK, area(0.0));
        assert_eq!(
            app_at(anywhere(), 75.0),
            Some(CHAT),
            "what floats is of no app to work in"
        );
        let own = std::process::id() as i32;
        desk.open_window(4, own, area(0.0));
        assert_eq!(
            app_at(anywhere(), 25.0),
            Some(EDITOR),
            "clicks fall through its drawings"
        );
        desk.float_window(5, EDITOR, area(50.0));
        assert_eq!(app_at(anywhere(), 75.0), Some(EDITOR), "its menu");
        let only = Work {
            only_app: Some("Chat"),
            ..anywhere()
        };
        assert_eq!(app_at(only, 25.0), Some(CHAT));
    }

    #[test]
    fn the_keys_are_with_the_app_that_types_and_not_with_the_one_in_front() {
        const SEARCH: i32 = 12;
        let chat = || Some(("org.example.chat".into(), "In Chat".into()));
        let editor = || Some(("org.example.editor".into(), "In Editor".into()));
        let with_search = |typing| {
            let desk = desk();
            desk.open_app(SEARCH, "Search", "org.example.search");
            desk.bring_forward(EDITOR);
            desk.say_who_types(Ok(Some(typing)));
            with_fields(desk)
        };
        let drive = anywhere(Mode::Drive);
        assert_eq!(typing(with_search(EDITOR), &drive), editor());
        let search = Some(("org.example.search".into(), "In Search".into()));
        assert_eq!(typing(with_search(SEARCH), &drive), search, "it opened over the editor");

        let behind = |mode| Work {
            behind: Some(process(CHAT)),
            ..anywhere(mode)
        };
        assert_eq!(typing(with_search(EDITOR), &behind(Mode::Background)), chat());
        assert_eq!(typing(with_search(EDITOR), &behind(Mode::Drive)), editor());
        let only = |name| Work {
            only_app: Some(name),
            ..anywhere(Mode::Drive)
        };
        assert_eq!(typing(with_search(SEARCH), &only("Chat")), chat());
        assert_eq!(typing(with_search(SEARCH), &only("Nobody")), None);
    }

    #[test]
    fn nobody_is_told_of_a_field_that_may_not_have_the_keys() {
        let work = anywhere(Mode::Drive);
        let area = Rect::new(0.0, 0.0, 100.0, 100.0);
        let desk = || with_fields(desk());
        let shown = desk();
        shown.open_window(1, EDITOR, area);
        assert!(
            typing(shown, &work).is_some(),
            "the system does not say, but nothing is over it"
        );
        let covered = desk();
        covered.open_window(1, EDITOR, area);
        covered.float_window(2, CHAT, area);
        assert_eq!(typing(covered, &work), None);
    }

    #[test]
    fn the_brain_takes_no_longer_bundle() {
        let app = |length| {
            let desk = FakeDesk::new();
            desk.open_app(EDITOR, "Editor", &"x".repeat(length));
            desk.front().and_then(bundle)
        };
        assert!(app(255).is_some() && app(256).is_none());
    }
}
