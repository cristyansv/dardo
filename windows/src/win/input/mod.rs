//! Input: window messages in Background mode, `SendInput` in Drive mode. Both
//! check first that what they reach is the app that was chosen.

mod background;
mod drive;

use freefall_console::backend::Input;
use freefall_console::plan::{Held, PlannedEvent};
use freefall_console::privacy::TargetBinding;
use freefall_protocol::Mode;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;

use super::probe;
use crate::keys;

/// Holds what the agent holds down in drive mode, so the modifier guard
/// skips it and `release_all` lets go of it.
#[derive(Default)]
pub struct WinInput {
    held: Held,
    /// The layout the keys in `held` went down with.
    held_layout: keys::HeldLayout<HKL>,
}

/// The window is the bound instance's (same pid, same start time).
fn owned_by(h: HWND, target: TargetBinding) -> bool {
    !h.0.is_null() && probe::pid_of(h) == target.pid && probe::start_time(target.pid) == Some(target.start_time)
}

impl Input for WinInput {
    fn post(&mut self, events: &[PlannedEvent], mode: Mode, target: Option<TargetBinding>) -> Result<(), String> {
        match mode {
            Mode::Background => background::send(events, target.ok_or("no_target_app")?),
            Mode::Drive => self.drive(events, target),
            Mode::DryRun | Mode::Guide => Err("bad_command: nothing is posted in this mode".into()),
        }
    }

    fn held(&self) -> Vec<String> {
        self.held.names()
    }

    fn release_all(&mut self) -> Result<Vec<String>, String> {
        self.release_with(keys::release_records)
    }

    fn let_go(&mut self) -> Result<Vec<String>, String> {
        self.release_with(keys::let_go_records)
    }
}
