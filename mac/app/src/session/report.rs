//! What the brain should know about the Mac besides the picture.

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
    pub hides: Option<(String, f64)>,
    pub drive: bool,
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

    pub fn report(&self, desk: &dyn Desk, focus: Option<AxFocus>, known: Known) -> ClientState {
        // The name of another app is nothing the brain may know.
        let front = desk
            .front()
            .filter(|front| self.only_app.is_none() || self.app(desk) == Some(front.pid));
        let bundle = front.as_ref().filter(|front| self.keys_go_to(front)).and_then(bundle);
        let pointer = desk.pointer();
        let (frames_held, frames_held_since) = known.hides.unzip();
        ClientState {
            held: known.down,
            frontmost_app: front.map(|front| front.name),
            frontmost_bundle: bundle,
            pointer: brain::Point {
                x: pointer.x.round(),
                y: pointer.y.round(),
            },
            drive_consent: Some(known.drive),
            ax_focus: focus,
            frames_held,
            frames_held_since,
        }
    }

    /// In Background they go to the app last worked in. The brain lets Return
    /// through in a few editors: a chat window behind one is not one.
    fn keys_go_to(&self, front: &App) -> bool {
        let elsewhere = self
            .behind
            .filter(|_| self.mode == Mode::Background && self.only_app.is_none());
        elsewhere.is_none_or(|app| app.pid == front.pid)
    }
}

fn bundle(app: &App) -> Option<String> {
    let bundle = app.bundle.as_ref()?;
    (bundle.chars().count() <= LONGEST_BUNDLE).then(|| bundle.clone())
}

#[cfg(test)]
mod tests {
    use freefall_system::Rect;
    use freefall_system::testing::FakeDesk;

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

    fn front(work: &Work) -> (Option<String>, Option<String>) {
        let report = work.report(&desk(), None, Known::default());
        (report.frontmost_app, report.frontmost_bundle)
    }

    fn editor() -> (Option<String>, Option<String>) {
        (Some("Editor".into()), Some("org.example.editor".into()))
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
            hides: Some(("a password field".into(), 1.5)),
            drive: true,
        };
        let report = anywhere(Mode::Drive).report(&desk(), Some(focus.clone()), known);
        assert_eq!((report.frontmost_app, report.frontmost_bundle), editor());
        assert_eq!((report.pointer.x, report.pointer.y), (10.0, 21.0));
        assert_eq!((report.held, report.ax_focus), (vec!["shift".to_string()], Some(focus)));
        assert_eq!(
            (report.frames_held.as_deref(), report.frames_held_since),
            (Some("a password field"), Some(1.5))
        );
        assert_eq!(report.drive_consent, Some(true));
    }

    #[test]
    fn with_an_app_to_work_in_no_other_one_is_named() {
        let only = |name, shared| Work {
            only_app: Some(name),
            shared,
            ..anywhere(Mode::Drive)
        };
        assert_eq!(front(&only("Chat", None)), (None, None));
        assert_eq!(front(&only("editor", None)), editor());
        // Another program of that name is not the one in the pictures.
        assert_eq!(front(&only("Editor", Some(process(12)))), (None, None));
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
    fn the_app_in_front_lends_its_name_only_to_its_own_keys() {
        let behind = |mode, pid| Work {
            behind: Some(process(pid)),
            ..anywhere(mode)
        };
        assert_eq!(front(&behind(Mode::Background, CHAT)), (editor().0, None));
        assert_eq!(front(&behind(Mode::Background, EDITOR)), editor());
        assert_eq!(front(&behind(Mode::Drive, CHAT)), editor());
        let desk = FakeDesk::new();
        desk.open_app(EDITOR, "Editor", &"x".repeat(256));
        let report = anywhere(Mode::Drive).report(&desk, None, Known::default());
        assert_eq!(report.frontmost_bundle, None);
    }
}
