//! Phrases that need no model, in English and in Spanish: "Abre Slack.",
//! "Siguiente canción", "turn it down a bit", "nueva pestaña", "scroll down two
//! pages", "open example.com".
//!
//! [`recognize`] reads what the user typed or said, and [`Intent::lines`] makes
//! command lines of it. They go through the safety gate and the mode of the
//! session like any other.
//!
//! The whole phrase has to be the order. Whatever could mean something else
//! ("baja el volumen a la mitad", "sube el archivo", "type a reply to Anna")
//! is for the model: a wrong order is much worse than a slow one.
//!
//! No clock and no I/O: the caller says what time it is.

mod cards;
mod dictation;
mod intent;
mod last;
mod link;
mod name;
mod orders;
mod pattern;
mod phrase;
mod pointer;
mod scroll;
mod words;

pub use dictation::{Dictation, is_unfinished};
pub use intent::{InstantError, Intent, did_not_run};
pub use last::Last;
pub use phrase::{Situation, is_dictation, recognize};
pub use pointer::pixel_at;
