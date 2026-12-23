//! One task, from what the user asked to what happened: look at the screen,
//! ask the model for command lines, run them through the safety gate, and
//! check the result.

mod behind;
mod card;
mod circles;
mod clocks;
mod drawings;
mod elements;
mod forecast;
mod halt;
mod hands;
mod hold;
mod journal;
mod outcome;
mod planner;
mod prompt;
mod reaction;
mod refusal;
mod repeats;
mod reply;
mod runner;
mod settings;
mod shortcuts;
mod sight;
mod story;
mod strokes;
mod surprise;
mod tasks;
#[cfg(test)]
mod testing;
mod unread;
mod verify;

pub use behind::{WHY_BEHIND, told_behind};
pub use card::answer_card;
pub use circles::{AGAIN, Circles, Round};
pub use clocks::Marks;
pub use drawings::drawing_news;
pub use elements::ElementStore;
pub use forecast::{Forecast, moves_focus};
pub use hands::{Copied, Hands, Line, LineId, Ran, Report};
pub use hold::FrameHold;
pub use journal::{Journal, untyped, without_tabs};
pub use outcome::Outcome;
pub use planner::{Briefing, Minds, Planner};
pub use prompt::AppNotes;
pub use reaction::Posted;
pub use refusal::lists_names;
pub use runner::{Parts, Runner};
pub use settings::{Settings, scale};
pub use story::{Ended, How};
pub use tasks::{Ids, Status, Task, Tasks};
pub use unread::{told_unread, why_unread};
