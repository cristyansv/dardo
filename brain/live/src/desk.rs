//! What Live needs from the session it runs in.

use std::rc::Rc;

use freefall_gate::Question;
use freefall_kernel::{Frame, Look};
use freefall_lines::{Element, Point};
use freefall_planner::Ended;
use freefall_protocol::brain::Unread;
use futures_util::future::LocalBoxFuture;
use serde_json::Value;
use tokio::time::Instant;

use crate::mind::Answer;

use crate::failure::Failure;
use crate::plan::Plan;

/// In place of words that nobody understood. They are no yes.
pub const NOT_UNDERSTOOD: &str = "…";

/// What the user sees of a live conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// The user began or stopped talking.
    Talking(bool),
    /// What they said. They may go on while it is not complete. `goes_on`:
    /// with what they asked for before, which was still under way or which the
    /// model asked about.
    Heard {
        words: String,
        complete: bool,
        goes_on: bool,
    },
    /// What they said was only for a line of a job that waits for them.
    Answered(String),
    /// They did not say yes to a line that waited for it, but something else:
    /// it was broken off, and is not to go by itself the next time.
    HeldBack,
    /// A few words from the model.
    Says(String),
    /// What they asked for did not work, and nobody goes on with it.
    Failed(Failure),
    /// The model found something here.
    Found(Point),
    /// What it is going to do for a longer request, and what of that is done.
    /// It takes the place of the one before.
    Plan(Plan),
    /// What the model answers, from the start of its reply. It goes on while
    /// it is not complete.
    Answers { words: String, complete: bool },
    /// The model is through with what they said until now. It may not have been
    /// for it, or only a noise: then nothing else is told.
    Through,
    /// The model's voice, to play after what plays now: 16-bit samples at
    /// [`RATE`](freefall_protocol::media::RATE), the low byte first.
    Voice(Vec<u8>),
    /// Drop what was not played yet.
    Hush,
    /// The model could not do something, and the conversation goes on. Why, in
    /// words that are safe to show.
    Problem(String),
    /// The user wants nobody to listen any more: the conversation is over.
    Muted,
}

/// What happens to what they asked for. Only a record of it is made from that.
#[derive(Debug)]
pub enum Note<'a> {
    /// The last sound of what they say was then. They may go on.
    Silent(Instant),
    /// They have finished, and nobody could read what they said, for this reason.
    NotHeard(&'a str),
    /// The model is asked now, and sees this picture.
    Asks(Option<&'a Rc<Frame>>),
    /// More of its reply is here.
    Writes,
    /// The next line for the app names something by its words, and has pixels for
    /// them by then.
    Names(&'a str),
    /// A command was done that is nothing for the app.
    Did(&'a str),
    /// A command did not get as far as the app.
    Refused { line: &'a str, why: &'a str },
    /// Somebody waited until the screen showed what the last line did.
    Looked(Look),
    /// The model is done with it.
    Answered(&'a Answer),
    /// The same, when it needed no model.
    Ordered(&'a Ordered),
}

/// The user's computer and tasks, as far as Live may touch them.
pub trait Desk {
    fn tell(&self, news: News);

    /// It changes nothing of what is done.
    fn note(&self, _: Note<'_>) {}

    /// The user begins to say something new: nothing is under way that it could
    /// be about, and nothing was asked. Its lines do not go on from the ones
    /// until now.
    fn begins(&self);

    /// What accessibility lists now, in frame pixels. `None`: the app cannot
    /// say.
    fn elements(&self) -> LocalBoxFuture<'_, Option<Vec<Element>>>;

    /// What to do for words that say it all, such as "next song". `None`: a
    /// model has to read them.
    fn order(&self, words: &str) -> Option<Order>;

    /// They said "cancel", and everything is about to stop. After that, this takes
    /// away what an app asks in front of them. `was_busy`: the word may be for what
    /// was under way here. `None`: no app can.
    fn cancel(&self, words: &str, was_busy: bool) -> Option<Order>;

    /// The line for what a request begins with, when that needs no model and the
    /// rest does: `open "Safari"` for "open Safari and find me a flight". `None`:
    /// the model writes all of it.
    fn first_step<'a>(&'a self, words: &'a str) -> LocalBoxFuture<'a, Option<String>>;

    /// Whether a text to write begins with these words. It may be long.
    fn is_dictation(&self, words: &str) -> bool;

    /// Nobody ends so: "tell Ana that I cannot come to the". They are looking
    /// for the next word.
    fn is_unfinished(&self, words: &str) -> bool;

    /// The one turn to act. Nothing else acts until it is dropped, not even
    /// between two of its lines. `None`: something else is acting.
    fn take_turn(&self) -> Option<Box<dyn ActingTurn>>;

    /// Hand a job over, to go on beside the conversation.
    fn delegate(&self, job: &str) -> Result<Delegated, String>;

    /// Note a task for later. The answer is its number.
    fn add_task(&self, title: &str) -> u64;

    /// The last tasks, for the model to read.
    fn tasks(&self) -> Value;

    /// The user wants this to be one of their own words, or none any more. The
    /// error says why it cannot.
    fn learn(&self, word: &str, on: bool) -> Result<(), String>;

    /// Stop everything that works for the user.
    fn stop(&self) -> LocalBoxFuture<'_, ()>;

    /// The user wants something now: whoever acts stops for that, and has let go
    /// when this ends. A note for the model: of what they had asked for elsewhere.
    fn make_room(&self) -> LocalBoxFuture<'_, Option<String>>;

    /// Why a text that went to a program in a terminal was not read. Before
    /// anybody says that it was sent. It is told once.
    fn unread(&self) -> LocalBoxFuture<'_, Option<Unread>>;

    /// A line that waits for the user, until they have answered.
    fn question(&self) -> Option<Question>;

    /// They said that, to the line that waits for them if there is one. `seen`:
    /// the one that waited when they began.
    fn answer(&self, words: &str, seen: Option<&Question>);
}

/// Something to do that needs no model.
pub struct Order {
    /// Whether it does no harm when the user had not finished.
    pub is_harmless: bool,
    /// It runs while it is awaited.
    pub run: LocalBoxFuture<'static, Ordered>,
}

/// What came of an order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ordered {
    /// For the model: the line that ran.
    Done(String),
    /// It ran, and what they see is not what they may expect: what it sent waits
    /// there, or what it opened is behind their windows. `told`: for the user.
    Waits { why: &'static str, told: &'static str },
    /// For the user: why it did not.
    Failed(String),
    /// The same, but nothing here is called so: the words mean something else.
    /// `tried`: for the model, the line and what the app said of it.
    Unknown { why: String, tried: Option<String> },
    /// There was nothing to do it to, and nobody has to hear of that.
    Nothing,
}

pub trait ActingTurn {
    /// One line, through the safety gate to the app. An error: it could not
    /// even begin. Dropping the answer stops the line.
    fn act<'a>(&'a self, line: &'a str) -> LocalBoxFuture<'a, Result<Ended, String>>;
}

/// A job that was handed over.
pub struct Delegated {
    pub task: u64,
    /// How it ended, in a few words, once it has.
    pub ended: LocalBoxFuture<'static, String>,
}
