//! What keeps the agent safe: the gate a line passes before it runs (`Gate`)
//! and the lock that lets one agent act at a time (`acting`).
//!
//! A line passes, in this order: the rules on typed text and shortcuts
//! (`rules`, `deny`), the fast path for an ordinary text field, a risk score
//! from the decider (`risk`), and the targets that ask at any score (`floor`).
//! In its turn it is checked again with the keys held then and the whole line
//! typed so far, and the user is asked, in words that name what is pressed
//! (`question`). When something cannot be known, it asks. Writing into a text
//! field never does, whatever the field is called: sending it does. So a button
//! like "Reply" asks only when something is written (`draft`).
//!
//! `tests/fixtures` holds what the gate says about thousands of texts, lines
//! and whole calls. Whoever changes a rule sees there everything it reaches.

pub mod acting;
mod agent;
mod combos;
pub mod deny;
mod draft;
mod fast_path;
mod fields;
mod floor;
mod gate;
mod harmless;
mod keyboard;
pub mod keys;
mod linear;
mod question;
mod reading;
mod risk;
pub mod rules;
mod scripts;
#[cfg(test)]
mod testing;
mod typed_line;
mod verdict;
mod word_tables;
pub mod words;

pub use fast_path::AX_FOCUS_FAILED;
pub use fields::{keeps_return, takes_text};
pub use gate::{Ask, Confirm, Gate, Landing, Settings};
pub use keyboard::Keyboard;
pub use typed_line::leaves_field_at;
pub use verdict::{Action, Verdict};
