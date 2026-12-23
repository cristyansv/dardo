//! What the hands are asked to do, and how it went.

use std::borrow::Cow;
use std::fmt::Display;
use std::time::Instant;

use freefall_lines::keys::Key;
use freefall_lines::{Button, Command, Deed, Hold, Reach, Tab, Verb};
use freefall_protocol::{Mode, NotDone};
use freefall_system::{Facts, Handle, Mapping, Point, Process, Rect};

/// What a person does with a mouse and a keyboard.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Move(Point),
    Click {
        at: Point,
        button: Button,
        count: u8,
    },
    Drag {
        from: Point,
        to: Point,
    },
    /// `by` is how far to the right and down, in points.
    Scroll {
        at: Point,
        by: (f64, f64),
        /// What it was asked for when that is no distance: where somebody can
        /// see what scrolls there, it goes that far.
        reach: Option<Reach>,
    },
    Type(String),
    Press(Vec<Key>),
    Hold(Key),
    Release(Key),
    HoldMouse(Button),
    ReleaseMouse,
    ReleaseAll,
}

#[derive(Clone)]
pub enum Order {
    Act(Action),
    Use(Box<Use>),
    /// An app, a folder, a page of System Settings or a link, as the user calls it.
    Open(String),
    /// A tab or a window, as the user calls it.
    Tab(Tab),
    /// What the app in front asks goes away. `any`: also when there is something
    /// to write in it.
    Cancel {
        any: bool,
    },
    /// A picture in PNG for the clipboard.
    Copy(Vec<u8>),
}

/// Something to do with an element of an app, not with a place.
#[derive(Clone)]
pub struct Use {
    pub element: Handle,
    /// What the agent saw of it when it chose it.
    pub as_it_was: Facts,
    pub deed: Deed,
    /// The part of the screens in the picture the agent saw.
    pub seen: Rect,
    /// Only through accessibility: when that fails, no click and no keys.
    pub only_ax: bool,
}

/// Where the hands may act.
#[derive(Debug, Clone, PartialEq)]
pub struct Scope {
    pub mode: Mode,
    /// The only app to act in: the agent sees nothing else. `None`: any.
    pub app: Option<Target>,
    /// Freefall's own windows are in the pictures too, so the agent means them
    /// when they are in front.
    pub sees_itself: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// Its name or its bundle id.
    pub name: String,
    /// The process whose windows are shared, once they are.
    pub shared: Option<Process>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    /// When it began, or the last moment when it was known not to be there yet.
    /// A picture from before does not show it.
    pub at: Instant,
    /// The name of the app that was opened and brought to the front.
    pub opened: Option<String>,
    /// What was typed may be in a password field. When only macOS knows, which
    /// tells it of the app in front, that is not said here.
    pub secret: bool,
    /// It sent a text to a program in a terminal, which may not have read it.
    pub unread: bool,
    /// A window of Freefall itself was in the way, and has gone behind the
    /// others first.
    pub stepped_aside: bool,
    /// What was opened, or gone to, is behind the windows of another app: in
    /// Background nothing comes to the front.
    pub stayed_behind: bool,
}

impl Done {
    pub fn since(at: Instant) -> Done {
        Done {
            at,
            opened: None,
            secret: false,
            unread: false,
            stepped_aside: false,
            stayed_behind: false,
        }
    }
}

/// Why something was not done, or stopped halfway.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    /// For the brain: a code, and after a colon what a model can do about it.
    pub error: Cow<'static, str>,
    /// For the user only. It may name another app.
    pub note: Option<String>,
    /// When it began, if any of it may have been done.
    pub at: Option<Instant>,
}

impl Refusal {
    pub fn new(code: NotDone) -> Refusal {
        Refusal::told(code.as_str())
    }

    pub(crate) fn saying(code: NotDone, what: impl Display) -> Refusal {
        Refusal::told(code.saying(what))
    }

    /// As another part says it, which may have no code for it.
    pub fn told(error: impl Into<Cow<'static, str>>) -> Refusal {
        Refusal {
            error: error.into(),
            note: None,
            at: None,
        }
    }

    pub(crate) fn noted(self, note: String) -> Refusal {
        Refusal {
            note: Some(note),
            ..self
        }
    }

    pub(crate) fn since(self, at: Instant) -> Refusal {
        Refusal { at: Some(at), ..self }
    }
}

impl Action {
    /// The line as something to do. `picture`: where the picture its numbers
    /// are about lies on the screens.
    pub fn read(line: &Command, picture: Option<Mapping>) -> Result<Action, Refusal> {
        let picture = || picture.ok_or_else(|| Refusal::new(NotDone::NoFrameMapping));
        let place = |(x, y): (i64, i64)| Ok(picture()?.on_screen(x as f64, y as f64));
        let click = |at, button, count| {
            Ok(Action::Click {
                at: place(at)?,
                button,
                count,
            })
        };
        match &line.verb {
            Verb::Move(at) => Ok(Action::Move(place(*at)?)),
            Verb::Click { at, button, times } => click(*at, *button, *times),
            Verb::Double(at) => click(*at, Button::Left, 2),
            Verb::Drag { from, to } => Ok(Action::Drag {
                from: place(*from)?,
                to: place(*to)?,
            }),
            Verb::Scroll { at, by } => Ok(Action::Scroll {
                at: place(*at)?,
                by: in_points(by, picture()?),
                reach: (!matches!(by, Reach::Pixels(..))).then(|| by.clone()),
            }),
            Verb::Type(text) => Ok(Action::Type(text.clone())),
            Verb::Press(keys) => Ok(Action::Press(keys.clone())),
            Verb::Hold(Hold::Key(key)) => Ok(Action::Hold(key)),
            Verb::Hold(Hold::Mouse(button)) => Ok(Action::HoldMouse(*button)),
            Verb::Release(Some(Hold::Key(key))) => Ok(Action::Release(key)),
            Verb::Release(Some(Hold::Mouse(_))) => Ok(Action::ReleaseMouse),
            Verb::Release(None) => Ok(Action::ReleaseAll),
            _ => Err(Refusal::saying(
                NotDone::BadCommand,
                "not something to do with the mouse or the keyboard",
            )),
        }
    }
}

impl Action {
    /// The place that says which app it is for.
    pub(crate) fn place(&self) -> Option<Point> {
        match self {
            Action::Move(at) | Action::Drag { from: at, .. } => Some(*at),
            Action::Click { at, .. } | Action::Scroll { at, .. } => Some(*at),
            _ => None,
        }
    }
}

/// The distance that is as long on the screen as it is in the picture.
fn in_points(reach: &Reach, picture: Mapping) -> (f64, f64) {
    let (right, down) = reach.pixels(picture.height);
    let point = |pixels: i64, length: f64, side: u32| pixels as f64 * length / f64::from(side);
    (
        point(right, picture.area.w, picture.width),
        point(down, picture.area.h, picture.height),
    )
}

#[cfg(test)]
mod tests {
    use freefall_lines::testing::line;
    use freefall_system::Display;

    use super::*;

    fn read(text: &str) -> Result<Action, Refusal> {
        let laptop = Display {
            id: 1,
            area: Rect::new(0.0, 0.0, 1000.0, 500.0),
            scale: 1.0,
        };
        let picture = laptop.picture_of(laptop.area, 1000);
        Action::read(&line(text), Some(picture))
    }

    #[test]
    fn a_line_says_what_to_do_and_where() {
        let at = Point::new(10.5, 20.5);
        let click = |button, count| Ok(Action::Click { at, button, count });
        assert_eq!(read("move 10 20"), Ok(Action::Move(at)));
        assert_eq!(read("click 10 20"), click(Button::Left, 1));
        assert_eq!(read("click 10 20 right"), click(Button::Right, 1));
        assert_eq!(read("double 10 20"), click(Button::Left, 2));
        let to = Point::new(30.5, 40.5);
        assert_eq!(read("drag 10 20 30 40"), Ok(Action::Drag { from: at, to }));
        assert_eq!(read("type \"hi\""), Ok(Action::Type("hi".into())));
        assert_eq!(
            read("press command+Shift+t"),
            Ok(Action::Press(vec!["cmd", "shift", "t"]))
        );
        assert_eq!(read("hold shift"), Ok(Action::Hold("shift")));
        assert_eq!(read("release shift"), Ok(Action::Release("shift")));
        assert_eq!(read("hold mouse"), Ok(Action::HoldMouse(Button::Left)));
        assert_eq!(read("release mouse"), Ok(Action::ReleaseMouse));
        assert_eq!(read("release all"), Ok(Action::ReleaseAll));
    }

    /// The picture has half as many pixels as the screen has points.
    #[test]
    fn a_scroll_is_as_long_on_the_screen_as_in_the_picture() {
        let screen = Display {
            id: 1,
            area: Rect::new(0.0, 0.0, 2000.0, 1000.0),
            scale: 2.0,
        };
        let read = |text| Action::read(&line(text), Some(screen.picture_of(screen.area, 1000)));
        let at = Point::new(21.0, 41.0);
        let scroll = |by, reach| Ok(Action::Scroll { at, by, reach });
        assert_eq!(read("scroll 10 20 0 400"), scroll((0.0, 800.0), None));
        assert_eq!(read("scroll 10 20 -80 0"), scroll((-160.0, 0.0), None));
        let up = Some(Reach::Pages(-1.0));
        assert_eq!(read("scroll 10 20 up"), scroll((0.0, -700.0), up), "and what was asked");
    }

    #[test]
    fn a_place_needs_a_picture() {
        let refused = Action::read(&line("click 10 20"), None).unwrap_err();
        assert_eq!(refused.error, "no_frame_mapping");
        assert!(Action::read(&line("press a"), None).is_ok());
    }

    #[test]
    fn what_is_said_or_shown_is_nothing_to_do() {
        for text in ["say \"hi\"", "done \"ok\"", "wait 100", "open \"Safari\""] {
            assert!(read(text).unwrap_err().error.starts_with("bad_command: "), "{text}");
        }
    }
}
