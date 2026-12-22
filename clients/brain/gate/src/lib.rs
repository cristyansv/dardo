//! What keeps the agent safe: the gate a line passes before it runs (`Gate`),
//! the lock that lets one agent act at a time (`acting`) and the check that a
//! frame shows only the app it may show (`privacy`).
//!
//! A line passes, in this order: the rules on typed text and shortcuts
//! (`rules`, `deny`), the fast path for an ordinary text field, a risk score
//! from the decider (`risk`), and the targets that ask at any score (`floor`).
//! In its turn it is checked again with the keys held then and the whole line
//! typed so far, and the user is asked, in words that name what is pressed
//! (`question`). When something cannot be known, it asks. Writing into a text
//! field never does, whatever the field is called: sending it does.
//!
//! `tests/fixtures` holds what the Python gate it was ported from said about
//! thousands of rules, texts and whole calls. It must go on saying the same.
//! On purpose it differs in 34 of the 10,443 calls (`runs.json`), which write
//! into a field with a name like "Reply", and in the words of its questions.

pub mod acting;
mod agent;
mod combos;
pub mod deny;
mod fast_path;
mod fields;
mod floor;
mod gate;
mod keyboard;
pub mod keys;
mod linear;
pub mod privacy;
#[rustfmt::skip]
pub mod pypatterns;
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

/// Python's character tables and the pattern translator (shared crate).
pub use freefall_pycompat::{pattern, pyclass};

pub use deny::{deny_text, normalize_for_deny, windows_deny_text};
pub use fast_path::{AX_FOCUS_FAILED, is_ordinary_field, is_ordinary_name};
pub use fields::is_text_input;
pub use gate::{Ask, Confirm, Gate, Landing, Settings};
pub use keyboard::Keyboard;
pub use typed_line::leaves_field_at;
pub use verdict::{Action, Verdict};
