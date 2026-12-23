//! What the brain should know about the Mac besides the picture.

use std::process;
use std::sync::Arc;

use freefall_eyes::{Scope, bundle_of, focus, typing};
use freefall_protocol::Mode;
use freefall_protocol::brain::{self, AxElement, AxFocus, ClientState};
use freefall_system::{App, Desk, Process};

/// Its programs tell of every field they have.
const OF_THE_SYSTEM: &str = "com.apple.";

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
        let app = typing(desk, scope)?;
        let (mut focus, bundle) = (focus(&desk.elements(app))?, bundle_of(&**desk, app));
        let is_over_another = matches!(scope, Scope::Screen { front: Some(front) } if front != app);
        let is_of_the_system = bundle.as_deref().is_some_and(|id| id.starts_with(OF_THE_SYSTEM));
        if is_over_another && is_of_the_system {
            // An open menu of the menu bar, such as Sound, keeps every key to itself.
            focus.takes_text.get_or_insert(false);
        }
        Some(Typing { bundle, focus })
    }

    /// As one of the elements. Nobody asked where it is.
    pub fn element(self) -> AxElement {
        let AxFocus {
            role,
            title,
            context,
            takes_text,
            ..
        } = self.focus;
        AxElement {
            role,
            title: Some(title).filter(|title| !title.is_empty()),
            dialog: context,
            app: self.bundle,
            takes_text,
            ..AxElement::default()
        }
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
    /// The pictures show the windows of Freefall too.
    pub sees_itself: bool,
}

impl Work<'_> {
    /// Its only app, else the one in front.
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

    /// What it may see and click: all that is on the screen, or its only app.
    pub fn sees(&self, desk: &dyn Desk) -> Option<Scope> {
        let app = self.app(desk);
        match self.only_app {
            Some(_) => app.map(Scope::App),
            None => Some(Scope::Screen { front: app }),
        }
    }

    /// Where a line goes that is for what is in front. A window of Freefall that
    /// no picture shows steps aside for it, and the gate has to judge it by the
    /// app under that one: a command is one in a terminal only.
    fn front(&self, desk: &dyn Desk) -> Option<App> {
        let own = process::id() as i32;
        match desk.front() {
            Some(front) if front.pid == own && !self.sees_itself => desk.app_under(own),
            front => front,
        }
    }

    pub fn report(&self, desk: &dyn Desk, typing: Option<Typing>, known: Known) -> ClientState {
        // The name of another app is nothing the brain may know.
        let front = self
            .front(desk)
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

#[cfg(test)]
mod tests {
    use freefall_system::testing::{FakeDesk, FakeElement};
    use freefall_system::{Attribute, Point, Rect};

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
            sees_itself: false,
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
            takes_text: Some(true),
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

    /// It is in no picture, and a text goes to the app under it.
    #[test]
    fn a_window_of_freefall_is_not_what_is_in_front() {
        let front = |work: Work| {
            let (desk, own) = (desk(), std::process::id() as i32);
            desk.open_window(1, EDITOR, Rect::new(0.0, 0.0, 100.0, 100.0));
            desk.open_app(own, "Freefall", "org.example.freefall");
            desk.open_window(2, own, Rect::new(0.0, 0.0, 100.0, 100.0));
            work.report(&desk, None, Known::default()).frontmost_app
        };
        let only = |name| Work {
            only_app: Some(name),
            ..anywhere(Mode::Drive)
        };
        assert_eq!(front(anywhere(Mode::Drive)).as_deref(), Some("Editor"));
        assert_eq!(front(only("Editor")).as_deref(), Some("Editor"));
        assert_eq!(front(only("Chat")), None);
        let sees_all = Work {
            sees_itself: true,
            ..anywhere(Mode::Drive)
        };
        assert_eq!(front(sees_all).as_deref(), Some("Freefall"));
    }

    #[test]
    fn it_sees_the_whole_screen_or_its_only_app() {
        let sees = |work: Work| work.sees(&desk());
        assert_eq!(sees(anywhere(Mode::Drive)), Some(Scope::Screen { front: Some(EDITOR) }));
        let only = |name| Work {
            only_app: Some(name),
            ..anywhere(Mode::Drive)
        };
        assert_eq!(sees(only("Chat")), Some(Scope::App(CHAT)));
        assert_eq!(sees(only("Nobody")), None, "and not what is there instead");
        let nobody = anywhere(Mode::Drive).sees(&FakeDesk::new());
        assert_eq!(nobody, Some(Scope::Screen { front: None }));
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

    /// They beep, and the message stays unwritten.
    #[test]
    fn a_menu_of_the_menu_bar_keeps_the_keys_to_itself() {
        const OVER: i32 = 12;
        let takes_text = |bundle: &str, role: &str, front: i32| {
            let desk = desk();
            desk.open_app(OVER, "Over", bundle);
            desk.bring_forward(front);
            desk.say_who_types(Ok(Some(OVER)));
            let root = FakeElement::new("AXApplication").of(OVER);
            let focused = Attribute::Element(FakeElement::new(role));
            desk.describe(OVER, root.with("AXFocusedUIElement", focused));
            let desk: Arc<dyn Desk> = Arc::new(desk);
            let scope = anywhere(Mode::Drive).scope(&*desk).unwrap();
            Typing::find(&desk, scope).unwrap().focus.takes_text
        };
        assert_eq!(takes_text("com.apple.controlcenter", "AXWindow", EDITOR), Some(false));
        assert_eq!(takes_text("com.apple.Spotlight", "AXTextField", EDITOR), Some(true));
        // Another app may not say that it has a field.
        assert_eq!(takes_text("org.example.launcher", "AXWindow", EDITOR), None);
        assert_eq!(takes_text("com.apple.finder", "AXOutline", OVER), None);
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
    fn what_has_the_keys_is_an_element_of_its_app() {
        let typing = |title: &str| Typing {
            bundle: Some("com.apple.Notes".into()),
            focus: AxFocus {
                role: "AXTextArea".into(),
                title: title.into(),
                context: Some("New note".into()),
                takes_text: Some(true),
                after_cmd: None,
            },
        };
        let field = typing("Note").element();
        assert_eq!((&*field.role, field.title.as_deref()), ("AXTextArea", Some("Note")));
        assert_eq!(field.dialog.as_deref(), Some("New note"));
        assert_eq!(field.app.as_deref(), Some("com.apple.Notes"));
        assert_eq!(field.takes_text, Some(true));
        assert_eq!(typing("").element().title, None);
    }
}
