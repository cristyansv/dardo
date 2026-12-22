//! What keeps the agent safe: the gate a line passes before it runs (`Gate`)
//! and the lock that lets one agent act at a time (`acting`).
//!
//! A line passes, in this order: the rules on typed text and shortcuts
//! (`rules`, `deny`), the fast path for an ordinary text field, a risk score
//! from the decider (`risk`), and the targets that ask at any score (`floor`).
//! In its turn it is checked again with the keys held then and the whole line
//! typed so far. What the user asked for in their own words then runs
//! (`asked_for`): "send it" is a yes to what sends. Anything else is a question,
//! in words that name what is pressed (`question`), and what pays always is. When
//! something cannot be known, it is one, too. Writing into a text field never is,
//! whatever the field is called: sending it is. So a button like "Reply" asks
//! only when something is written (`draft`).
//!
//! The user says what becomes of a question (`Asks`): it waits for a yes, or they
//! are only told, and the line runs unless they say no. Money that they never
//! spoke of waits for a yes either way, and so does what they said not to do.
//! What they only dictated ("escribe llego tarde") is no question: a line that
//! sends it is refused, and the model leaves it in its field (`dictated`).
//!
//! `tests/fixtures` holds what the gate says about thousands of texts, lines
//! and whole calls. Whoever changes a rule sees there everything it reaches.

pub mod acting;
mod agent;
mod asked_for;
mod combos;
pub mod deny;
mod dictated;
mod draft;
mod effect;
mod fast_path;
mod fields;
mod floor;
mod gate;
mod harmless;
mod keyboard;
pub mod keys;
mod linear;
mod phrases;
mod question;
mod reading;
mod reply;
mod risk;
pub mod rules;
mod scripts;
#[cfg(test)]
mod testing;
mod typed_line;
mod verdict;
mod warm;
mod word_tables;
pub mod words;

pub use asked_for::{AskedFor, asks_first, refers_back};
pub use effect::Effect;
pub use fast_path::AX_FOCUS_FAILED;
pub use fields::{is_password, keeps_return, sends_with_return, takes_text};
pub use gate::{Ask, Asks, Confirm, Gate, Landing, Settings};
pub use keyboard::Keyboard;
pub use reply::{Question, Reply, is_an_answer, stops_nothing};
pub use typed_line::leaves_field_at;
pub use verdict::{Action, Verdict};
pub use warm::warm;
