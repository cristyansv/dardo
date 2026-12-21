//! What keeps the agent safe: the gate a line passes before it runs (`Gate`),
//! the lock that lets one agent act at a time (`acting`) and the check that a
//! frame shows only the app it may show (`privacy`).
//!
//! A line passes, in this order: the rules on typed text and shortcuts
//! (`rules`, `deny`), the fast path for an ordinary text field, a risk score
//! from the decider (`risk`), and the targets that ask at any score (`floor`).
//! In its turn it is checked again with the keys held then and the whole line
//! typed so far, and the user is asked. When something cannot be known, it
//! asks.
//!
//! The Python gate (`freefall/safety/gate.py`) stays the reference. The rules
//! get every input its tests fed them, and sweeps of key combinations and code
//! points (`tests/parity.rs`); the words, every text in `words.json`; the gate,
//! every call in `runs.json`. All must answer the same, in the same words.
//! Regenerate the fixtures after any change to it: `make parity-fixtures`,
//! `tests/fixtures/words.py` and `tests/fixtures/runs.py`.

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
pub use fields::TEXT_INPUT_ROLES;
pub use gate::{Ask, Confirm, Gate, Landing, Settings};
pub use keyboard::Keyboard;
pub use typed_line::leaves_field_at;
pub use verdict::{Action, Verdict};
