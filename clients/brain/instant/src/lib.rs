//! A few phrases that need no model: "scroll down two pages", "nueva
//! pestaña", "press cmd+t", "open example.com".
//!
//! [`recognize`] reads what the user typed or said, and [`Intent::line`] makes
//! a command line of it. That line goes through the safety gate and the mode
//! of the session like any other. What only looks like one of these phrases
//! ("open the settings and turn on dark mode", "type a reply to Anna") is a
//! task for the model.
//!
//! No clock and no I/O: the caller says what time it is.

mod intent;
mod link;
mod phrase;
mod pointer;
mod shortcut;
mod words;

pub use intent::{InstantError, Intent, did_not_run};
pub use phrase::{Scrolled, Situation, recognize};
pub use pointer::pixel_at;
