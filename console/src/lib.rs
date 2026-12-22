//! What the programs for Windows and Linux share: one program each, with the
//! brain inside. It shows the brain the screen, does what it asks for, and
//! talks with the user in a terminal.
//!
//! A program gives [`runner::main`] its [`runner::System`]: the [`backend`]
//! of that system and what watches the user's mouse and keyboard. Everything
//! that is decided is decided here, on any system, with [`fakes`] in tests.
//!
//! - [`session`]: what is shown, done and stopped; [`plan`], [`privacy`] and
//!   [`safety`] are its rules, [`link`] its brain.
//! - [`runner`]: from the arguments ([`args`]) over the user's yes
//!   ([`consent`]) to the end of a task, in a [`terminal`].

pub mod args;
pub mod backend;
pub mod canvas;
pub mod consent;
pub mod fakes;
pub mod link;
pub mod plan;
pub mod privacy;
pub mod runner;
pub mod safety;
pub mod session;
pub mod terminal;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
