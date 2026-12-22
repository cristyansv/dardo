//! Letting go of the mouse.

use std::rc::Rc;
use std::time::Duration;

use freefall_gate::{Action, Verdict};
use freefall_kernel::Frame;
use freefall_lines::{Command, Hold, Verb};
use tokio::time::timeout;

use super::{Parts, Runner};
use crate::hands::Line;
use crate::story::How;

/// How long each of the two lines that let go of the mouse may take.
const LET_GO: Duration = Duration::from_secs(2);

impl Runner {
    /// Never leave a mouse button down. Letting go where the pointer is now
    /// would press what is under it, so it goes back to where it went down
    /// first. Both lines undo a press the gate allowed, and run after a stop.
    pub(crate) async fn let_go(&self) {
        let Some(frame) = self.parts.ring.newest() else {
            return;
        };
        for (button, at) in self.mouse_down.take() {
            self.parts.forecast.borrow_mut().pointer_moved(at);
            for verb in [Verb::Move(at), Verb::Release(Some(Hold::Mouse(button)))] {
                // The client runs lines in order: when the move takes too
                // long, the button still goes up after it.
                if timeout(LET_GO, self.undo(&Command::new(verb), &frame)).await == Ok(false) {
                    return;
                }
            }
        }
    }

    async fn undo(&self, cmd: &Command, frame: &Rc<Frame>) -> bool {
        let Parts { gate, hands, .. } = &self.parts;
        let id = hands.begin(cmd, frame);
        let verdict = gate
            .finalize(cmd, Verdict::allow("let go where the button went down"))
            .await;
        if verdict.action == Action::Deny {
            return false;
        }
        let line = Line {
            id,
            cmd,
            frame,
            picture: None,
            ax_only: false,
            sends: false,
        };
        let ran = hands.run(line).await;
        let worked = ran.is_ok();
        self.ended(cmd, ran.map_or_else(How::Failed, |_| How::Ran));
        worked
    }
}
