//! What a line needs of the Mac before it can show something: which window or
//! element it is on, and whether a password field is there.

use std::sync::Arc;
use std::time::Duration;

use freefall_lines::{Command, Place, Verb, drawing};
use freefall_protocol::NotDone;
use freefall_protocol::brain::InkShape;
use freefall_system::{Desk, Display, Facts, Handle, Mapping, Point, Rect, Window};

use crate::drawing::Drawing;
use crate::following::Host;
use crate::geometry::display_of;
use crate::placing::{self, Ground};
use crate::shape::Shape;

const NO_PICTURE: &str = NotDone::NoFrameMapping.as_str();
/// From where the companion lands to the words under it.
const UNDER_COMPANION: f64 = 34.0;

/// What a line shows and where, for [`Stage::draw`](crate::Stage::draw).
pub struct Landing(pub(crate) Result<Wish, &'static str>);

pub(crate) enum Wish {
    Draw(Box<Placed>),
    Point {
        at: Point,
        marks: Vec<Drawing>,
        home: Display,
    },
    Look(Look),
    Erase(Erase),
    Clear,
}

pub(crate) struct Placed {
    pub drawing: Drawing,
    pub home: Display,
    pub host: Host,
    pub over_password: bool,
    pub pointer: Point,
}

/// Where the brain looks.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Look {
    pub is_round: bool,
    pub area: Rect,
    pub home: Display,
    /// The windows of the only app it may see. `None`: it sees everything.
    pub clip: Option<Arc<[Rect]>>,
    pub lasts: Duration,
}

pub(crate) enum Erase {
    Named(String),
    Area(Rect),
}

impl Landing {
    /// Of a line that shows something. `picture` is what its numbers are
    /// about, `element` what it names, and `only` the app that is shared when
    /// not everything is. `passwords` finds the password fields of an app.
    ///
    /// It asks the Mac and its apps, which can take long: for another thread.
    pub fn find(
        desk: &dyn Desk,
        line: &Command,
        picture: Option<Mapping>,
        element: Option<&(Handle, Facts)>,
        only: Option<i32>,
        passwords: impl Fn(&Handle) -> Vec<Rect>,
    ) -> Landing {
        match &line.verb {
            Verb::Clear => return Landing(Ok(Wish::Clear)),
            Verb::Erase(what) => return Landing(Ok(Wish::Erase(erase(what, picture)))),
            _ => {}
        }
        let (displays, pointer) = (desk.displays(), desk.pointer());
        let element = element.map(|(handle, facts)| (handle, facts.area));
        let ground = match element {
            None => picture.map(Ground::Picture),
            Some((_, area)) => area.and_then(|area| {
                let display = display_of(area.center(), &displays)?.area;
                Some(Ground::Element { area, display })
            }),
        };
        let shown = Shown::read(line, ground.unwrap_or(Ground::Nowhere));
        let place = shown.as_ref().and_then(Shown::place);
        let home = display_of(place.map_or(pointer, Rect::center), &displays);
        let (Some(shown), Some(home)) = (shown, home) else {
            return Landing(Err(NO_PICTURE));
        };

        let app = only.or(element.map(|(handle, _)| handle.pid()));
        let window = place.and_then(|place| window_under(desk, place.center(), app));
        let app = place.and(app.or(window.as_ref().map(|window| window.pid)));
        let fields = app.map_or_else(Vec::new, |pid| passwords(&desk.elements(pid)));
        let over_password = |drawing: &Drawing| {
            let bounds = drawing.shape.bounds().map(|bounds| bounds.grown(4.0));
            bounds.is_some_and(|bounds| fields.iter().any(|field| bounds.common(*field).is_some()))
        };
        Landing(Ok(match shown {
            Shown::Point(at, mut marks) => {
                marks.retain(|mark| !over_password(mark));
                Wish::Point { at, marks, home }
            }
            Shown::Drawing(drawing, line) => Wish::Draw(Box::new(Placed {
                over_password: over_password(&drawing),
                drawing,
                home,
                host: Host::new(window, element, line),
                pointer,
            })),
        }))
    }

    /// Of what did not work, on the display that the user is at.
    pub fn of_failure(desk: &dyn Desk, what: &str, tried: &[String]) -> Landing {
        let pointer = desk.pointer();
        let Some(home) = display_of(pointer, &desk.displays()) else {
            return Landing(Err(NO_PICTURE));
        };
        Landing(Ok(Wish::Draw(Box::new(Placed {
            drawing: Drawing::failure(what, tried),
            home,
            host: Host::Nothing,
            over_password: false,
            pointer,
        }))))
    }

    /// Of the ring or the frame that says where the brain looks.
    pub fn of_look(desk: &dyn Desk, shape: InkShape, area: Rect, lasts: Duration, only: Option<i32>) -> Landing {
        let Some(home) = display_of(area.center(), &desk.displays()) else {
            return Landing(Err(NO_PICTURE));
        };
        let windows = |app: i32| {
            let windows = desk.windows().into_iter();
            let its = windows.filter(|window| window.pid == app && window.layer == 0);
            its.map(|window| window.area).collect()
        };
        Landing(Ok(Wish::Look(Look {
            is_round: shape == InkShape::Circle,
            area,
            home,
            clip: only.map(windows),
            lasts,
        })))
    }
}

/// What a line shows, before anybody asks the Mac what is there.
enum Shown<'a> {
    /// With its line.
    Drawing(Drawing, &'a drawing::Drawing),
    /// The companion goes there and stays a while.
    Point(Point, Vec<Drawing>),
}

impl Shown<'_> {
    fn read(line: &Command, ground: Ground) -> Option<Shown<'_>> {
        match &line.verb {
            Verb::Draw(line) => Some(Shown::Drawing(Drawing::read(line, ground)?, line)),
            Verb::Point(place, label) => Shown::point(place, label, ground),
            _ => None,
        }
    }

    /// An element is outlined, and without a label it is its name that shows.
    fn point<'a>(place: &Place, label: &str, ground: Ground) -> Option<Shown<'a>> {
        let (area, name) = match (place, ground) {
            (Place::On(target), Ground::Element { area, .. }) => (area, target.element.short_name()),
            (Place::At(at), Ground::Picture(picture)) => (Rect::at(placing::point(*at, picture)), ""),
            _ => return None,
        };
        let at = area.center();
        let mut marks = Vec::new();
        let mut below = at.y + UNDER_COMPANION;
        if area.w > 2.0 && area.h > 2.0 {
            marks.push(Drawing::plain(Shape::Box(area.grown(4.0)), ""));
            below = below.max(area.bottom() + 8.0);
        }
        let words = if label.is_empty() { name } else { label };
        if !words.is_empty() {
            marks.push(Drawing::plain(Shape::Label(Point::new(at.x, below)), words));
        }
        Some(Shown::Point(at, marks))
    }

    /// `None`: nowhere in particular.
    fn place(&self) -> Option<Rect> {
        match self {
            Shown::Drawing(drawing, _) => drawing.shape.bounds(),
            Shown::Point(at, _) => Some(Rect::at(*at)),
        }
    }
}

fn erase(what: &drawing::Erase, picture: Option<Mapping>) -> Erase {
    match what {
        drawing::Erase::Named(name) => Erase::Named(name.clone()),
        // Without its picture it is nowhere, and erases nothing.
        drawing::Erase::In(part) => {
            Erase::Area(picture.map_or(Rect::default(), |picture| placing::area(*part, picture)))
        }
    }
}

/// The front one there that is not Freefall's. `app`: only one of that app.
fn window_under(desk: &dyn Desk, place: Point, app: Option<i32>) -> Option<Window> {
    let me = std::process::id().cast_signed();
    desk.windows().into_iter().find(|window| {
        let is_wanted = app.map_or(window.pid != me, |app| window.pid == app);
        is_wanted && window.layer == 0 && window.alpha > 0.0 && window.area.contains(place)
    })
}

#[cfg(test)]
mod tests {
    use freefall_system::testing::{FakeDesk, FakeElement};

    use super::*;
    use crate::testing::line;

    const WINDOW: Rect = Rect::new(100.0, 50.0, 500.0, 250.0);
    const PICTURE: Mapping = Mapping {
        width: 1000,
        height: 500,
        display: 1,
        area: WINDOW,
    };
    const FIELD: Rect = Rect::new(240.0, 90.0, 120.0, 24.0);

    fn desk() -> FakeDesk {
        let desk = FakeDesk::new();
        desk.open_window(9, 50, WINDOW);
        desk
    }

    /// The password field is in the app 50.
    fn passwords(app: &Handle) -> Vec<Rect> {
        if app.pid() == 50 { vec![FIELD] } else { Vec::new() }
    }

    fn find(desk: &FakeDesk, text: &str) -> Result<Wish, &'static str> {
        Landing::find(desk, &line(text), Some(PICTURE), None, None, passwords).0
    }

    fn placed(landing: Result<Wish, &'static str>) -> Placed {
        match landing {
            Ok(Wish::Draw(placed)) => *placed,
            _ => panic!("nothing is drawn"),
        }
    }

    fn button(pid: i32, area: Rect) -> (Handle, Facts) {
        let handle: Handle = FakeElement::new("AXButton").of(pid).placed(area);
        let facts = handle.facts().unwrap();
        (handle, facts)
    }

    #[test]
    fn a_drawing_is_on_the_window_under_it() {
        let desk = desk();
        desk.open_window(8, 60, Rect::new(500.0, 200.0, 300.0, 300.0));
        let on = |text: &str| placed(find(&desk, text)).host.window_id();
        assert_eq!(on("box 100 100 200 100"), Some(9));
        assert_eq!(on("box 900 400 50 50"), Some(8), "the front one");
        let bare = FakeDesk::new();
        assert_eq!(placed(find(&bare, "box 100 100 200 100")).host.window_id(), None);
    }

    #[test]
    fn it_is_never_over_a_password_field() {
        let desk = desk();
        desk.describe(50, FakeElement::new("AXApplication").of(50));
        let over = |text: &str| placed(find(&desk, text)).over_password;
        assert!(over("box 260 60 200 120"));
        assert!(!over("box 0 0 40 40"));
        assert!(over("box 200 60 78 120"), "nearly touching it");
        assert!(over("label 400 100 \"x\"") && over("step 1 270 100"), "words need room");
        assert!(!over("answer \"x\""), "one about nothing goes where there is nothing");
    }

    #[test]
    fn the_password_fields_are_those_of_the_app_it_is_on() {
        let asked = |line: &Command, element: Option<&(Handle, Facts)>, only| {
            let desk = desk();
            for pid in [50, 60, 70] {
                desk.describe(pid, FakeElement::new("AXApplication").of(pid));
            }
            let asked = std::cell::RefCell::new(Vec::new());
            let ask = |app: &Handle| {
                asked.borrow_mut().push(app.pid());
                Vec::new()
            };
            Landing::find(&desk, line, Some(PICTURE), element, only, ask);
            asked.into_inner()
        };
        let element = button(60, Rect::new(200.0, 100.0, 50.0, 20.0));
        assert_eq!(asked(&line("box 0 0 40 40"), None, None), [50], "the one of its window");
        assert_eq!(
            asked(&line("box #1"), Some(&element), None),
            [60],
            "the one of its element"
        );
        assert_eq!(
            asked(&line("box 0 0 40 40"), None, Some(70)),
            [70],
            "the one that is shared"
        );
        assert_eq!(asked(&line("point 5 5 \"x\""), None, None), [50]);
        assert!(
            asked(&line("answer \"x\""), None, Some(70)).is_empty(),
            "it is over nothing in particular"
        );
    }

    #[test]
    fn numbers_mean_nothing_without_their_picture() {
        let desk = desk();
        for text in ["box 1 1 5 5", "point 5 5", "answer 5 5 \"x\""] {
            let landing = Landing::find(&desk, &line(text), None, None, None, passwords);
            assert_eq!(landing.0.err(), Some(NO_PICTURE), "{text}");
        }
        let nowhere = (button(50, WINDOW).0, Facts::default());
        let landing = Landing::find(&desk, &line("box #1"), None, Some(&nowhere), None, passwords);
        assert_eq!(landing.0.err(), Some(NO_PICTURE), "nor an element that is on no screen");
        for text in ["answer \"x\"", "erase 1 1 5 5", "erase @a", "clear"] {
            assert!(
                Landing::find(&desk, &line(text), None, None, None, passwords).0.is_ok(),
                "{text}"
            );
        }
    }

    #[test]
    fn an_answer_about_nothing_is_on_the_display_of_the_pointer() {
        let desk = desk();
        let right = Display {
            id: 2,
            area: Rect::new(1440.0, 0.0, 1000.0, 900.0),
            scale: 1.0,
        };
        desk.add_display(right);
        desk.point(Point::new(1500.0, 10.0));
        let answer = placed(find(&desk, "answer \"x\""));
        assert_eq!((answer.home, answer.host.window_id()), (right, None));
        assert_eq!(placed(find(&desk, "answer 10 10 \"x\"")).home.id, 1);
    }

    #[test]
    fn on_an_element_it_belongs_to_its_window_too() {
        let desk = desk();
        desk.open_window(8, 60, WINDOW);
        let element = button(50, Rect::new(200.0, 100.0, 50.0, 20.0));
        let landing = Landing::find(&desk, &line("box #1"), None, Some(&element), None, passwords);
        let placed = placed(landing.0);
        assert!(
            matches!(placed.host, Host::Element { window: Some(9), .. }),
            "one of its app, also behind another"
        );
        assert_eq!(placed.drawing.shape, Shape::Box(Rect::new(196.0, 96.0, 58.0, 28.0)));
    }

    #[test]
    fn a_point_outlines_its_element_and_has_its_words_below() {
        let desk = desk();
        let marks = |landing: Landing| match landing.0 {
            Ok(Wish::Point { at, marks, .. }) => (at, marks),
            _ => panic!("no point"),
        };
        let label = |x: f64, y: f64, words| Drawing::plain(Shape::Label(Point::new(x, y)), words);

        let landing = Landing::find(
            &desk,
            &line("point 20 20 \"Search\""),
            Some(PICTURE),
            None,
            None,
            passwords,
        );
        assert_eq!(
            marks(landing),
            (Point::new(110.3, 60.3), vec![label(110.3, 94.3, "Search")]),
            "under the companion"
        );
        let landing = Landing::find(&desk, &line("point 20 20"), Some(PICTURE), None, None, passwords);
        assert_eq!(marks(landing).1, []);

        let area = Rect::new(150.0, 150.0, 100.0, 80.0);
        let element = button(50, area);
        let outline = Drawing::plain(Shape::Box(area.grown(4.0)), "");
        for (text, words) in [("point #1 \"Search\"", "Search"), ("point #1", "Save")] {
            let landing = Landing::find(&desk, &line(text), None, Some(&element), None, passwords);
            assert_eq!(
                marks(landing),
                (
                    Point::new(200.0, 190.0),
                    vec![outline.clone(), label(200.0, 238.0, words)]
                )
            );
        }

        let secret = button(50, FIELD);
        desk.describe(50, FakeElement::new("AXApplication").of(50));
        let landing = Landing::find(
            &desk,
            &line("point #1 \"Password\""),
            None,
            Some(&secret),
            None,
            passwords,
        );
        assert_eq!(
            marks(landing).1,
            [label(300.0, 136.0, "Password")],
            "no outline over the field"
        );
    }

    #[test]
    fn a_look_stays_in_the_windows_of_the_shared_app() {
        let desk = desk();
        desk.open_window(8, 60, Rect::new(0.0, 0.0, 10.0, 10.0));
        let look = |only| match Landing::of_look(&desk, InkShape::Circle, FIELD, Duration::from_secs(1), only).0 {
            Ok(Wish::Look(look)) => look,
            _ => panic!("no look"),
        };
        assert_eq!(look(None).clip, None);
        assert_eq!(look(Some(50)).clip.as_deref(), Some(&[WINDOW][..]));
        assert_eq!(
            look(Some(70)).clip.as_deref(),
            Some(&[][..]),
            "it has none: nothing shows"
        );
        assert!(look(None).is_round);
    }
}
