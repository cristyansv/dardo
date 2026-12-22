//! What waits to be written to a service.

use tokio::sync::mpsc::UnboundedReceiver;

use crate::service::Input;

/// When more than this waits for a slow connection, the oldest sound is not
/// worth sending any more.
const MOST_WAITING: usize = 500;

/// What the conversation has for the service, in order. What one connection
/// did not get to write goes over the next one.
pub struct Outbox {
    inputs: UnboundedReceiver<Input>,
    first: Option<Input>,
}

impl Outbox {
    pub fn new(inputs: UnboundedReceiver<Input>) -> Outbox {
        Outbox { inputs, first: None }
    }

    /// It stays the next one until it is `done`. `None`: that was all.
    pub async fn next(&mut self) -> Option<&Input> {
        while self.first.is_none() {
            let input = self.inputs.recv().await?;
            let is_late = matches!(input, Input::Sound(_)) && self.inputs.len() > MOST_WAITING;
            self.first = (!is_late).then_some(input);
        }
        self.first.as_ref()
    }

    pub fn done(&mut self) {
        if let Some(Input::Screen(shot)) = self.first.take() {
            let _ = shot.sent.send(());
        }
    }

    pub fn is_over(&self) -> bool {
        self.inputs.is_closed()
    }
}
