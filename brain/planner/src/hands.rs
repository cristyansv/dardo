//! The port for the client: it runs the lines and says what it sees.

use std::rc::Rc;
use std::sync::Arc;

use freefall_kernel::Frame;
use freefall_lines::{Command, Element, Point};
use futures_util::future::LocalBoxFuture;

use crate::clocks::Marks;
use crate::reaction::Posted;

/// What the client last said about itself.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// The name of the app in front.
    pub front_app: Option<String>,
    /// The client read it after the last line that moved keyboard focus: the
    /// focus is there, or nobody can say where.
    pub is_new: bool,
    /// The element with keyboard focus, if no line moved focus since.
    pub focus: Option<Arc<Element>>,
    /// The keys and buttons that are down.
    pub held: Vec<String>,
}

/// Names one line on the wire.
pub type LineId = u64;

/// A part of the screen, for the clipboard.
pub struct Copied {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// A checked line, ready to run.
pub struct Line<'a> {
    pub id: LineId,
    pub cmd: &'a Command,
    /// The frame the model saw when it wrote the line.
    pub frame: &'a Rc<Frame>,
    /// What a `copy` puts on the clipboard.
    pub picture: Option<Copied>,
    /// Set accessibility focus or fail: no click or keys at the element's
    /// centre instead. The gate let the line through on that condition.
    pub ax_only: bool,
    /// It is there to send what is written, and that has to leave its field.
    pub sends: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ran {
    pub posted: Posted,
    /// The app an `open` brought, by the name it shows.
    pub opened: Option<String>,
    /// A window of Freefall itself, which no picture shows, was in the way of the
    /// line and has gone behind the others.
    pub stepped_aside: bool,
    /// What an `open` or a `tab` is about did not come to the front, since
    /// Background is on.
    pub stayed_behind: bool,
}

pub trait Hands {
    fn report(&self) -> Report;

    /// A line is about to be checked. The client may fly to where it will
    /// act; nothing is posted yet.
    fn begin(&self, cmd: &Command, frame: &Frame) -> LineId;

    /// What a click there would press, when the client can tell.
    fn under(&self, at: Point, frame: &Frame) -> LocalBoxFuture<'static, Option<Arc<Element>>>;

    /// What has the keys now, when the client can tell.
    fn keys(&self) -> LocalBoxFuture<'static, Option<Arc<Element>>>;

    /// Whether the model may write to them: it has seen that this is their chat, or
    /// somebody named them. If not, it may once it has looked. Without this,
    /// nobody says.
    fn knows(&self, _reader: &str) -> bool {
        true
    }

    /// Post a line and wait until the client ran it. It is posted before the
    /// first `await`, so nothing can come between the last check and it.
    fn run<'a>(&'a self, line: Line<'a>) -> LocalBoxFuture<'a, Result<Ran, String>>;

    /// A line that began was never posted: take its preview back.
    fn withdraw(&self, id: LineId);

    /// How long each step of a line took. Again when more is known.
    fn clocks(&self, id: LineId, marks: &Marks);
}
