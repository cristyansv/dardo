//! The Mac app without its windows: what the user chose, a session with the
//! brain, and what there is to see.
#![cfg(target_os = "macos")]
#![allow(dead_code, reason = "the app that uses the session comes next")]

mod choice;
mod memory;
mod microphone;
mod notice;
mod open;
mod ports;
mod session;
mod settings;
mod sharing;
mod shortcut;
mod tasks;
#[cfg(test)]
mod testing;
mod view;
mod wish;
mod words;

pub use notice::Notice;
pub use ports::{Brain, Brains, Guard, Mac, Places, Ports, Provider, Running, Secrets, Sound, SpeechModel};
pub use settings::{Settings, Speed};
pub use sharing::Sharing;
pub use shortcut::{Modifier, Shortcut};
pub use tasks::{STAGES, State, Step, Task};
pub use view::{Card, Download, Fix, NewKey, Problem, Rehearsal, Status, Talk, View};
pub use wish::Wish;
