//! What the hands are asked to do, and how it went.

use std::borrow::Cow;
use std::time::Instant;

use freefall_lines::Command;
use freefall_lines::keys::KEY_NAMES;
use freefall_system::{Facts, Handle, Mapping, Point, Process, Rect};

/// The canonical name of a key, such as "cmd" or "return".
pub type Key = &'static str;

pub fn key(name: &str) -> Option<Key> {
    KEY_NAMES.iter().find(|key| **key == name).copied()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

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
    /// An app, a folder or a link, as the user calls it.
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
    pub how: How,
    /// The part of the screens in the picture the agent saw.
    pub seen: Rect,
    /// Only through accessibility: when that fails, no click and no keys.
    pub only_ax: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum How {
    Press,
    Focus,
    Type(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Shows and says, and never acts.
    Guide,
    /// Says what it would do.
    DryRun,
    /// Acts without the user's pointer and without bringing apps forward.
    Background,
    /// Moves the user's pointer and types where the user would.
    Drive,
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
    /// When it began. A picture from before does not show it.
    pub at: Instant,
    /// The name of the app that was opened and brought to the front.
    pub opened: Option<String>,
}

impl Done {
    pub(crate) fn since(at: Instant) -> Done {
        Done { at, opened: None }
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
        let place = |spot: Option<(i64, i64)>| {
            let (Some((x, y)), Some(picture)) = (spot, picture) else {
                return Err(Refusal::new(NO_PLACE));
            };
            Ok(picture.on_screen(x as f64, y as f64))
        };
        let a_key = |name| key(name).ok_or_else(|| Refusal::new("bad_command: no such key"));
        let click = |button, count| {
            Ok(Action::Click {
                at: place(line.point())?,
                button,
                count,
            })
        };
        match line.verb.as_str() {
            "move" => Ok(Action::Move(place(line.point())?)),
            "click" => click(button(line), line.int("count").clamp(1, 3) as u8),
            "double" => click(Button::Left, 2),
            "drag" => Ok(Action::Drag {
                from: place(line.point())?,
                to: place(line.end_point())?,
            }),
            "scroll" => Ok(Action::Scroll {
                at: place(line.point())?,
                across: wheel(line.int("dx")),
                down: wheel(line.int("dy")),
            }),
            "type" => Ok(Action::Type(line.text().into())),
            "press" => Ok(Action::Press(line.keys().map(a_key).collect::<Result<_, _>>()?)),
            "hold" if line.holds_mouse() => Ok(Action::HoldMouse(button(line))),
            "hold" => Ok(Action::Hold(a_key(line.key())?)),
            "release" => match line.key() {
                "all" => Ok(Action::ReleaseAll),
                "mouse" => Ok(Action::ReleaseMouse),
                name => Ok(Action::Release(a_key(name)?)),
            },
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

fn button(line: &Command) -> Button {
    match line.args.get("button").and_then(|name| name.as_str()) {
        Some("right") => Button::Right,
        Some("middle") => Button::Middle,
        _ => Button::Left,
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
    use freefall_lines::{Parsed, parse_line};
    use freefall_system::Display;

    use super::*;

    fn read(line: &str) -> Result<Action, Refusal> {
        let laptop = Display {
            id: 1,
            area: Rect::new(0.0, 0.0, 1000.0, 500.0),
            scale: 1.0,
        };
        let picture = laptop.picture_of(laptop.area, 1000);
        Action::read(&parsed(line), Some(picture))
    }

    fn parsed(line: &str) -> Command {
        match parse_line(line, None, None, 0, None, false) {
            Some(Parsed::Command(command)) => command,
            _ => panic!("not a line: {line}"),
        }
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
        let refused = Action::read(&parsed("click 10 20"), None).unwrap_err();
        assert_eq!(refused.error, "no_frame_mapping");
        assert!(Action::read(&parsed("press a"), None).is_ok());
    }

    #[test]
    fn what_is_said_or_shown_is_nothing_to_do() {
        for line in ["say \"hi\"", "done \"ok\"", "wait 100", "open \"Safari\""] {
            assert!(read(line).unwrap_err().error.starts_with("bad_command: "), "{line}");
        }
    }
}
