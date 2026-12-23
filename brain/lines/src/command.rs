//! What a line asks for.

use std::fmt::{self, Display, Formatter};

use crate::drawing::{Drawing, Erase};
use crate::element::{Element, Target};
use crate::keys::{self, Key, has_line_break};
use crate::place::{Area, Place, Point};
use crate::quotes::quote;
use crate::reach::Reach;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Button {
    #[default]
    Left,
    Right,
    Middle,
}

/// A line that made sense. Shown as text it is that line as everybody reads it, however the model wrote it.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub verb: Verb,
    /// As the model wrote it, which is what it hears about it.
    pub written: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verb {
    Move(Point),
    Click {
        at: Point,
        button: Button,
        times: u8,
    },
    Double(Point),
    Drag {
        from: Point,
        to: Point,
    },
    Scroll {
        at: Point,
        by: Reach,
    },
    /// Into whatever has the keyboard focus.
    Type(String),
    Press(Vec<Key>),
    Hold(Hold),
    /// `None`: whatever is held.
    Release(Option<Hold>),
    /// Something with an element of the list. The app looks it up again.
    Use(Target, Deed),
    /// An app, a folder or a link.
    Open(String),
    /// The tab or the window of that name, whichever app has it.
    Tab(String),
    /// This part of the picture goes to the clipboard.
    Copy(Area),
    /// Milliseconds.
    Wait(u64),
    /// The model wants to see this part bigger.
    Inspect(Area),
    Say(String),
    Done(String),
    Note(String),
    Task(Task),
    /// The companion goes there, with a label or without.
    Point(Place, String),
    Draw(Drawing),
    Erase(Erase),
    /// Every drawing goes.
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hold {
    Key(Key),
    Mouse(Button),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Deed {
    Press,
    Focus,
    Type(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Task {
    Add(String),
    Activate(u64),
    Done(u64),
}

/// What a line does to the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// It changes something in an app: it posts input, opens or copies.
    Acts,
    /// It uses the mouse or the keyboard, and by itself changes nothing.
    Prepares,
    /// It only draws or points over the screen.
    Shows,
    /// Nothing: the brain does it by itself.
    None,
}

impl Command {
    /// One that no model wrote.
    pub fn new(verb: Verb) -> Command {
        let written = verb.to_string();
        Command { verb, written }
    }

    /// The words of a line that writes, says or opens something.
    pub fn text(&self) -> &str {
        match &self.verb {
            Verb::Type(text) | Verb::Use(_, Deed::Type(text)) => text,
            Verb::Open(name) | Verb::Tab(name) => name,
            Verb::Say(text) | Verb::Done(text) | Verb::Note(text) | Verb::Task(Task::Add(text)) => text,
            Verb::Draw(drawing) => &drawing.words,
            _ => "",
        }
    }

    /// The text that goes in as from a keyboard.
    pub fn typed(&self) -> Option<&str> {
        match &self.verb {
            Verb::Type(text) | Verb::Use(_, Deed::Type(text)) => Some(text),
            _ => None,
        }
    }

    /// The keys that go down.
    pub fn keys(&self) -> &[Key] {
        match &self.verb {
            Verb::Press(keys) => keys,
            Verb::Hold(Hold::Key(key)) => std::slice::from_ref(key),
            _ => &[],
        }
    }

    /// Return goes down, whatever goes down with it: a line break in what is
    /// typed is one.
    pub fn presses_return(&self) -> bool {
        self.keys().contains(&"return") || self.typed().is_some_and(has_line_break)
    }

    /// Something on the screen changes, or it has done nothing: so it is with a
    /// click and with Return.
    pub fn has_to_show(&self) -> bool {
        match &self.verb {
            Verb::Click { .. } | Verb::Double(_) | Verb::Use(_, Deed::Press) => true,
            _ => self.keys().contains(&"return"),
        }
    }

    /// The element of the list that the line names.
    pub fn target(&self) -> Option<&Target> {
        match &self.verb {
            Verb::Use(target, _) | Verb::Point(Place::On(target), _) => Some(target),
            Verb::Draw(drawing) => drawing.target(),
            _ => None,
        }
    }

    pub fn element(&self) -> Option<&Element> {
        self.target().map(|target| target.element.as_ref())
    }

    /// Where the pointer is needed, or where the line shows something. Where a drag starts.
    pub fn point(&self) -> Option<Point> {
        match &self.verb {
            Verb::Move(at) | Verb::Click { at, .. } | Verb::Double(at) | Verb::Scroll { at, .. } => Some(*at),
            Verb::Drag { from, .. } => Some(*from),
            Verb::Copy(area) | Verb::Inspect(area) => Some((area.x, area.y)),
            Verb::Point(Place::At(at), _) => Some(*at),
            _ => None,
        }
    }

    /// Where the pointer is after the line.
    pub fn end_point(&self) -> Option<Point> {
        match &self.verb {
            Verb::Drag { to, .. } => Some(*to),
            _ => self.point(),
        }
    }

    pub fn holds_mouse(&self) -> bool {
        matches!(self.verb, Verb::Hold(Hold::Mouse(_)))
    }

    pub fn effect(&self) -> Effect {
        match self.verb {
            Verb::Click { .. } | Verb::Double(_) | Verb::Drag { .. } | Verb::Scroll { .. } => Effect::Acts,
            Verb::Type(_) | Verb::Press(_) | Verb::Hold(_) | Verb::Use(..) => Effect::Acts,
            Verb::Open(_) | Verb::Tab(_) | Verb::Copy(_) => Effect::Acts,
            Verb::Move(_) | Verb::Release(_) => Effect::Prepares,
            Verb::Point(..) | Verb::Draw(_) | Verb::Erase(_) | Verb::Clear => Effect::Shows,
            Verb::Wait(_) | Verb::Inspect(_) => Effect::None,
            Verb::Say(_) | Verb::Done(_) | Verb::Note(_) | Verb::Task(_) => Effect::None,
        }
    }

    pub fn acts(&self) -> bool {
        self.effect() == Effect::Acts
    }

    /// It changes what is drawn over the screen.
    pub fn draws(&self) -> bool {
        matches!(self.verb, Verb::Draw(_) | Verb::Erase(_) | Verb::Clear)
    }
}

impl Display for Command {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.verb.fmt(f)
    }
}

impl Display for Verb {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Verb::Move((x, y)) => write!(f, "move {x} {y}"),
            Verb::Click {
                at: (x, y),
                button,
                times,
            } => {
                write!(f, "click {x} {y}")?;
                if *button != Button::Left {
                    write!(f, " {button}")?;
                }
                if *times > 1 {
                    write!(f, " x{times}")?;
                }
                Ok(())
            }
            Verb::Double((x, y)) => write!(f, "double {x} {y}"),
            Verb::Drag {
                from: (x1, y1),
                to: (x2, y2),
            } => write!(f, "drag {x1} {y1} {x2} {y2}"),
            Verb::Scroll { at: (x, y), by } => write!(f, "scroll {x} {y} {by}"),
            Verb::Type(text) => write!(f, "type {}", quote(text)),
            Verb::Press(keys) => write!(f, "press {}", keys::joined(keys)),
            Verb::Hold(what) => write!(f, "hold {what}"),
            Verb::Release(Some(what)) => write!(f, "release {what}"),
            Verb::Release(None) => write!(f, "release all"),
            Verb::Use(target, Deed::Press) => write!(f, "press {target}"),
            Verb::Use(target, Deed::Focus) => write!(f, "focus {target}"),
            Verb::Use(target, Deed::Type(text)) => write!(f, "type {target} {}", quote(text)),
            Verb::Open(what) => write!(f, "open {}", quote(what)),
            Verb::Tab(name) => write!(f, "tab {}", quote(name)),
            Verb::Copy(area) => write!(f, "copy {area}"),
            Verb::Wait(ms) => write!(f, "wait {ms}"),
            Verb::Inspect(area) => write!(f, "inspect {area}"),
            Verb::Say(words) => write!(f, "say {}", quote(words)),
            Verb::Done(words) => write!(f, "done {}", quote(words)),
            Verb::Note(words) => write!(f, "note {}", quote(words)),
            Verb::Task(Task::Add(words)) => write!(f, "task add {}", quote(words)),
            Verb::Task(Task::Activate(id)) => write!(f, "task activate {id}"),
            Verb::Task(Task::Done(id)) => write!(f, "task done {id}"),
            Verb::Point(place, label) => {
                write!(f, "point {place}")?;
                match label.is_empty() {
                    true => Ok(()),
                    false => write!(f, " {}", quote(label)),
                }
            }
            Verb::Draw(drawing) => drawing.fmt(f),
            Verb::Erase(what) => write!(f, "erase {what}"),
            Verb::Clear => write!(f, "clear"),
        }
    }
}

impl Display for Button {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Button::Left => "left",
            Button::Right => "right",
            Button::Middle => "middle",
        })
    }
}

impl Hold {
    /// The key, or `mouse` whichever its button.
    pub fn name(self) -> &'static str {
        match self {
            Hold::Key(key) => key,
            Hold::Mouse(_) => "mouse",
        }
    }
}

impl Display for Hold {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Hold::Key(key) => f.write_str(keys::written(key)),
            Hold::Mouse(Button::Left) => f.write_str("mouse"),
            Hold::Mouse(button) => write!(f, "mouse {button}"),
        }
    }
}
