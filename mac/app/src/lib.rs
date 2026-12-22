//! The Mac app without its windows: what the user chose, a session with the
//! brain, and what there is to see.
#![cfg(target_os = "macos")]

mod app;
mod choice;
mod claude;
mod errands;
mod memory;
mod microphone;
mod mind;
mod notice;
mod open;
mod ports;
mod session;
mod settings;
mod sharing;
mod shortcut;
mod show;
mod tasks;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod tongue;
mod view;
mod wait;
mod wish;
mod words;

pub use app::{first_view, run};
pub use claude::{Claude, Missing};
pub use freefall_stage::Speed;
pub use freefall_update::{Release, Update, Version};
pub use notice::Notice;
pub use ports::{Brain, Brains, Guard, Mac, Places, Ports, Provider, Running, Secrets, Sound, SpeechModel};
pub use settings::Settings;
pub use sharing::{Sharing, list};
pub use shortcut::{Modifier, Shortcut};
pub use tasks::{STAGES, State, Step, Task};
pub use view::{Card, Download, Fix, NewKey, Problem, Rehearsal, Status, Talk, View, Way};
pub use wish::Wish;
