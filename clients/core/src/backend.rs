//! What each system does for a session. [`crate::fakes`] does it on any of
//! them, without touching the screen, the mouse or the keyboard.

use freefall_picture::Picture;
use freefall_protocol::Mode;
use freefall_protocol::brain::{AxElement, Display};

use crate::plan::{Mapping, PlannedEvent};
use crate::privacy::{AxNode, CapturePlan, ProcessProbe, TargetBinding, WindowInfo};

/// One look at the screen.
#[derive(Debug, Clone)]
pub struct Frame {
    pub picture: Picture,
    /// The app instance all of its pixels came from, in Private mode.
    pub owner: Option<TargetBinding>,
}

pub trait Capture {
    /// Read again where the displays are. Not needed where every answer is
    /// read anew.
    fn refresh(&mut self) {}
    fn displays(&self) -> Vec<Display>;
    /// `[x, y, w, h]` of a display in global points.
    fn display_bounds(&self, display: u32) -> Option<[f64; 4]>;
    /// Top-level windows, the topmost first.
    fn windows(&self) -> Vec<WindowInfo>;
    /// What `plan` allows, and nothing else. `None`: nothing of it is there
    /// any more. An error ends the session.
    fn grab(&mut self, display: u32, plan: &CapturePlan) -> Result<Option<Frame>, String>;
}

#[derive(Debug, Clone, PartialEq)]
pub enum AxAction {
    Press,
    Focus,
    Insert(String),
}

pub trait Accessibility {
    /// What the app shows, in the pixels of a picture. Reads that process
    /// only.
    fn tree(&mut self, target: TargetBinding, picture: &Mapping) -> Result<Vec<AxNode>, String>;
    /// Without the pointer.
    fn act(&mut self, target: TargetBinding, element: &AxElement, action: &AxAction) -> Result<(), String>;
}

/// Whoever implements it keeps a [`crate::plan::Held`], leaves what the agent
/// holds out when it asks whether the user holds a key, and lets go of it
/// before it returns an error halfway.
pub trait Input {
    /// As the brain is told of it.
    fn name(&self) -> &'static str;
    /// In Background mode to `target` only, without the user's pointer; in
    /// Drive mode as the mouse and the keyboard of the computer.
    fn post(&mut self, events: &[PlannedEvent], mode: Mode, target: Option<TargetBinding>) -> Result<(), String>;
    /// What the agent holds down, by the names the brain is told.
    fn held(&self) -> Vec<String> {
        vec![]
    }
    /// Let go of it where the pointer is. Returns what it was.
    fn release_all(&mut self) -> Result<Vec<String>, String> {
        Ok(vec![])
    }
    /// Let go of it because of a stop: a button first goes back to where it
    /// went down.
    fn let_go(&mut self) -> Result<Vec<String>, String> {
        self.release_all()
    }
}

pub struct Backends {
    pub capture: Box<dyn Capture>,
    pub ax: Box<dyn Accessibility>,
    pub input: Box<dyn Input>,
    pub probe: Box<dyn ProcessProbe>,
}
