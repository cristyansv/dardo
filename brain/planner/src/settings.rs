//! What a run may do and how long it may take, as the session set it up.

use std::time::Duration;

use freefall_kernel::model::Space;
use freefall_kernel::{Frame, Platform};
use freefall_lines::Scale;
use freefall_protocol::Mode;

#[derive(Debug, Clone)]
pub struct Settings {
    pub mode: Mode,
    /// The user shares one app: the frames show only its windows, and in
    /// Drive keys go to its process.
    pub private: bool,
    pub platform: Platform,
    /// The space the model writes X Y in.
    pub space: Space,
    /// The language the user speaks; empty: not set.
    pub language: String,
    /// The client draws shapes, cards and ink.
    pub draw: bool,
    /// Those drawings are in the screenshots.
    pub draw_visible: bool,
    pub frames_per_turn: usize,
    pub max_tokens: u32,
    /// The largest number, and the longest time: as many and as long as it takes.
    pub max_turns: u32,
    pub max_time: Duration,
    /// How long the screen may take to react to an action.
    pub reaction: Duration,
    /// The lines are about nothing that is on the screen: they run also while
    /// the client keeps it back.
    pub blind: bool,
}

impl Settings {
    pub fn guide(&self) -> bool {
        self.mode == Mode::Guide
    }

    pub fn dry_run(&self) -> bool {
        self.mode == Mode::DryRun
    }

    /// Keys reach one app's process and never the system: Spotlight or the
    /// app switcher would do nothing, or reach the wrong app.
    pub fn keys_go_to_one_app(&self) -> bool {
        self.mode == Mode::Background || (self.mode == Mode::Drive && self.private)
    }
}

/// What the numbers count in a line that a model writes about this frame.
pub fn scale(space: Space, frame: &Frame) -> Scale {
    let (width, height) = (frame.width.into(), frame.height.into());
    match space {
        Space::Pixels => Scale::Pixels(width, height),
        Space::Norm1000 => Scale::Grid(width, height),
    }
}
