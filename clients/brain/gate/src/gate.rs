//! The safety gate of one task: which lines run, which ask the user first and
//! which never run.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::config::RiskCheck;
use freefall_kernel::{Decider, Frame, Platform};
use freefall_lines::Command;
use futures_util::future::LocalBoxFuture;
use serde_json::Value;

use crate::keyboard::Keyboard;
use crate::verdict::Verdict;

/// Where a line lands, as far as the planner can tell before it runs.
#[derive(Debug, Clone, Default)]
pub struct Landing {
    /// The table elements it acts on: under a click or the pointer, or with
    /// keyboard focus for Space, Return and typed text. An element line
    /// carries its own.
    pub targets: Vec<Value>,
    /// Keys and buttons the lines planned before it hold down.
    pub held: BTreeSet<String>,
    /// The bundle id of the app keys go to, when it is surely still in front.
    pub app: Option<String>,
}

/// The question a line needs answered before it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    /// The line, what it lands on and the keys already down:
    /// `press #2 (button "OK") (held: cmd)`.
    pub summary: String,
    pub reason: String,
    pub held: BTreeSet<String>,
}

/// The user's side of the gate.
pub trait Confirm {
    /// The keys and buttons the client says are down now, as it names them.
    /// `None`: it sent a report nobody can read.
    fn reported_held(&self) -> Option<Vec<String>>;

    /// The verdict of a line in its turn, before the user is asked.
    fn decided(&self, cmd: &Command, verdict: &Verdict);

    /// Whether the user says yes. No answer is a no.
    fn ask(&self, ask: Ask) -> LocalBoxFuture<'_, bool>;
}

#[derive(Debug, Clone)]
pub struct Settings {
    /// The client's computer, not the brain's.
    pub platform: Platform,
    /// False in a dry run: nothing is posted, so nobody is asked.
    pub live: bool,
    /// Off: only quit and close shortcuts ask. The deny rules always apply.
    pub confirmations: bool,
    /// Off counts in a dry run only.
    pub risk_check: RiskCheck,
    pub fast_path: bool,
    /// 0 to 1; at or above it the user is asked.
    pub threshold: f64,
    pub timeout: Duration,
}

pub struct Gate {
    decider: Option<Rc<dyn Decider>>,
    user: Rc<dyn Confirm>,
    settings: Settings,
    keyboard: Rc<Keyboard>,
}

impl Gate {
    /// Without a decider (no key for one yet) the offline word check judges
    /// alone.
    pub fn new(
        decider: Option<Rc<dyn Decider>>,
        user: Rc<dyn Confirm>,
        settings: Settings,
        keyboard: Rc<Keyboard>,
    ) -> Gate {
        Gate {
            decider,
            user,
            settings,
            keyboard,
        }
    }

    /// The rules and a risk score, without asking anybody: safe to run ahead
    /// and for several lines at once. `fast` false skips the fast path, for a
    /// line whose field refused keyboard focus.
    pub async fn assess(
        &self,
        cmd: &Command,
        frame: Option<&Rc<Frame>>,
        context: &str,
        landing: &Landing,
        fast: bool,
    ) -> Verdict {
        let _ = (cmd, frame, context, landing, fast, &self.decider, &self.settings);
        todo!()
    }

    /// The verdict in line order: checked again with the keys held now, asked
    /// to the user when it must be, and remembered when the line runs.
    pub async fn finalize(&self, cmd: &Command, verdict: Verdict) -> Verdict {
        let _ = (cmd, verdict, &self.user);
        todo!()
    }

    /// The keys and buttons held by the lines that ran.
    pub fn held(&self) -> BTreeSet<String> {
        self.keyboard.held()
    }

    /// A line that was finalized did not run after all.
    pub fn restore_held(&self, held: BTreeSet<String>) {
        self.keyboard.restore_held(held);
    }

    pub fn mouse_held(&self) -> bool {
        todo!()
    }
}
