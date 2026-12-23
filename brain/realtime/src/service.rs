//! The port for a service that hears, sees and speaks.

use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::Frame;
use freefall_kernel::speech::Samples;
use futures_util::future::LocalBoxFuture;
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;

/// What goes to a service.
#[derive(Debug)]
pub enum Input {
    /// What the microphone hears, at [`RATE`](freefall_protocol::media::RATE).
    Sound(Samples),
    Screen(Shot),
    /// Something the model did not ask about and should know.
    Note(String),
    /// What came of a call.
    Result {
        id: String,
        tool: String,
        result: Value,
    },
}

/// The screen, or the part of it that changed.
#[derive(Debug)]
pub struct Shot {
    pub frame: Rc<Frame>,
    /// Which part it is, in words for the model. `None`: the whole screen.
    pub part: Option<String>,
    /// Told once it was written. When it is dropped before, it was not.
    pub sent: oneshot::Sender<()>,
}

/// What comes from a service.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The user began or stopped talking.
    Talking(bool),
    /// More of what they say. A complete one is all of it, from the start, and
    /// has no words when it was only a noise.
    Heard {
        words: String,
        complete: bool,
    },
    /// More of what the model says.
    Said(String),
    /// Its voice: 16-bit samples at 24 kHz, the low byte first.
    Voice(Vec<u8>),
    Call {
        id: String,
        tool: String,
        args: Value,
    },
    /// It no longer wants these calls done.
    Cancelled(Vec<String>),
    /// The user talked over the model: the rest of its reply is not coming.
    Interrupted,
    /// That was all of the model's reply.
    Finished,
    /// The service could not do something. Why, in words that are safe to
    /// show.
    Problem(String),
}

/// What a service takes, and how it behaves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Facts {
    /// Screenshots a second.
    pub fps: f64,
    /// The same right after an action: the next step depends on what it did.
    pub burst_fps: f64,
    /// The service keeps this many screenshots and bills all of them again
    /// with every reply, so the part that changed has to do when it can.
    /// `None`: they are a film to it.
    pub kept: Option<usize>,
    /// Of a screenshot, in pixels.
    pub longest_side: Option<usize>,
    /// It listens while it speaks, and what the user says then breaks nothing
    /// off by itself.
    pub duplex: bool,
    /// It knows how much of its voice was played, and says when the user talks
    /// over the rest.
    pub follows_playback: bool,
    /// How long it may take to get ready. `None`: it does not say when it is.
    pub ready_within: Option<Duration>,
    /// It gives up on a connection where it hears nothing for longer.
    pub silence_after: Option<Duration>,
}

/// A service that is connected and ready.
pub trait Service {
    fn facts(&self) -> Facts;

    /// Carry what goes in and what comes out until the conversation is over
    /// there. The answer is why it is. Dropping it ends the conversation.
    fn carry(
        self: Box<Self>,
        inputs: UnboundedReceiver<Input>,
        events: UnboundedSender<Event>,
    ) -> LocalBoxFuture<'static, String>;
}
