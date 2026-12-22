//! What the hands are asked to do, and how it went.

use std::borrow::Cow;
use std::time::Instant;

use freefall_lines::keys::Key;
use freefall_lines::{Button, Command, Deed, Hold, Verb};
use freefall_protocol::Mode;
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
    /// In lines of a wheel. `down` below 0 moves on, as a wheel says it.
    Scroll {
        at: Point,
        across: i32,
        down: i32,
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
    /// The app to act in. `None`: any.
    pub app: Option<Target>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// Its name or its bundle id.
    pub name: String,
    /// The process whose windows are shared, once they are.
    pub shared: Option<Process>,
    /// The agent sees nothing else, and must not touch anything else.
    pub alone: bool,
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
}

impl Done {
    pub fn since(at: Instant) -> Done {
        Done {
            at,
            opened: None,
            secret: false,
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
    pub fn new(error: impl Into<Cow<'static, str>>) -> Refusal {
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

pub(crate) const NO_PLACE: &str = "no_frame_mapping";

/// Pixels of a picture to a line of a wheel.
const LINE: f64 = 40.0;

impl Action {
    /// The line as something to do. `picture`: where the picture its numbers
    /// are about lies on the screens.
    pub fn read(line: &Command, picture: Option<Mapping>) -> Result<Action, Refusal> {
        let place = |(x, y): (i64, i64)| {
            let picture = picture.ok_or_else(|| Refusal::new(NO_PLACE))?;
            Ok(picture.on_screen(x as f64, y as f64))
        };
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
            Verb::Scroll { at, by: (right, down) } => Ok(Action::Scroll {
                at: place(*at)?,
                across: wheel(*right),
                down: wheel(*down),
            }),
            Verb::Type(text) => Ok(Action::Type(text.clone())),
            Verb::Press(keys) => Ok(Action::Press(keys.clone())),
            Verb::Hold(Hold::Key(key)) => Ok(Action::Hold(key)),
            Verb::Hold(Hold::Mouse(button)) => Ok(Action::HoldMouse(*button)),
            Verb::Release(Some(Hold::Key(key))) => Ok(Action::Release(key)),
            Verb::Release(Some(Hold::Mouse(_))) => Ok(Action::ReleaseMouse),
            Verb::Release(None) => Ok(Action::ReleaseAll),
            _ => Err(Refusal::new(
                "bad_command: not something to do with the mouse or the keyboard",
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

/// At least one line for any distance.
fn wheel(pixels: i64) -> i32 {
    match (pixels as f64 / LINE).round() as i32 {
        0 => -pixels.signum() as i32,
        lines => -lines,
    }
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

    #[test]
    fn a_scroll_is_in_lines_of_a_wheel() {
        let at = Point::new(10.5, 20.5);
        let scroll = |across, down| Ok(Action::Scroll { at, across, down });
        assert_eq!(read("scroll 10 20 0 400"), scroll(0, -10));
        assert_eq!(read("scroll 10 20 -80 0"), scroll(2, 0));
        assert_eq!(read("scroll 10 20 5 -5"), scroll(-1, 1), "a little is a line");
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
