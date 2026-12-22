//! A brain and an app, whatever is between them.

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// What either says to the other.
#[derive(Debug, PartialEq)]
pub enum Message {
    /// An event, as JSON.
    Text(String),
    /// A picture or sound, with the header that says which.
    Media(Vec<u8>),
}

/// One end between a brain and an app in the same program. Letting go of
/// `told` ends the session.
pub struct Connection {
    pub heard: UnboundedReceiver<Message>,
    pub told: UnboundedSender<Message>,
}

impl Connection {
    /// Both ends.
    pub fn pair() -> (Connection, Connection) {
        let (to_one, one) = unbounded_channel();
        let (to_other, other) = unbounded_channel();
        let end = |heard, told| Connection { heard, told };
        (end(one, to_other), end(other, to_one))
    }
}
