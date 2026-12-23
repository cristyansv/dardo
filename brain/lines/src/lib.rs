//! The lines a model writes: `click 10 20`, `type "hi"`, `press cmd+t`, `box #3 "Search"`.
//!
//! The brain reads a line as soon as the model has ended it, the gate judges what it says, and the app that does it
//! reads the same line again. All of them do it with this crate.

pub mod apps;
pub mod called;
mod command;
mod cutter;
pub mod drawing;
mod element;
pub mod folders;
mod grammar;
pub mod keys;
mod kind;
pub mod links;
mod number;
mod order;
mod place;
mod quotes;
mod reach;
pub mod settings;
mod stream;
mod table;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use command::{Button, Command, Deed, Effect, Hold, Nth, Tab, Task, Verb};
pub use cutter::Cutter;
pub use element::{Element, Elements, TEXT_FIELDS, Target, clean};
pub use grammar::{Grammar, MAX_OPENED, MAX_TYPED, MAX_WAIT_MS, Rejected, is_verb, verb_of};
pub use order::{received, sent};
pub use place::{Area, GRID, Place, Point, Scale};
pub use quotes::{all_said, quote, said};
pub use reach::{MIN_SCROLLED, Reach};
pub use stream::Stream;
pub use table::{ElementTable, MAX_ELEMENTS};
