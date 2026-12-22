//! What an app tells its brain, in the order it was said.

use std::cell::Cell;

use freefall_protocol::media::{self, MediaKind};
use serde::Serialize;
use tokio::sync::mpsc::UnboundedSender;

use crate::clock::SessionClock;
use crate::connection::Message;

/// Letting go of it ends the session.
pub struct Wire {
    pub clock: SessionClock,
    out: UnboundedSender<Message>,
    events: Cell<u64>,
    sounds: Cell<u32>,
}

impl Wire {
    pub fn new(out: UnboundedSender<Message>) -> Wire {
        Wire {
            clock: SessionClock::start(),
            out,
            events: Cell::default(),
            sounds: Cell::default(),
        }
    }

    pub fn tell(&self, event: &str, data: &impl Serialize) {
        self.events.set(self.events.get() + 1);
        let text = freefall_protocol::encode(event, None, self.clock.now(), self.events.get(), data);
        self.send(Message::Text(text));
    }

    /// The picture with that number.
    pub fn show(&self, number: u32, jpeg: &[u8]) {
        let picture = media::encode(MediaKind::ScreenFrame, self.clock.now(), number, jpeg);
        self.send(Message::Media(picture));
    }

    /// What the microphone hears, at 24 kHz.
    pub fn hear(&self, sound: &[i16]) {
        self.sounds.set(self.sounds.get() + 1);
        let bytes: Vec<u8> = sound.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let sound = media::encode(MediaKind::AudioIn, self.clock.now(), self.sounds.get(), &bytes);
        self.send(Message::Media(sound));
    }

    fn send(&self, message: Message) {
        // When the brain is gone, whoever hears it finds out.
        let _ = self.out.send(message);
    }
}

#[cfg(test)]
mod tests {
    use freefall_protocol::brain::{ClientEvent, Incoming, MemorySet};
    use freefall_protocol::ev;
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;

    #[tokio::test]
    async fn the_brain_understands_it() {
        let (out, mut brain) = unbounded_channel();
        let wire = Wire::new(out);
        let memory = MemorySet {
            text: "likes tea".into(),
        };
        wire.tell(ev::MEMORY_SET, &memory);
        wire.show(7, b"a picture");
        wire.hear(&[1, -2]);
        let Some(Message::Text(text)) = brain.recv().await else {
            panic!("an event")
        };
        assert_eq!(Incoming::parse(&text).unwrap().event, ClientEvent::MemorySet(memory));
        for (kind, number, content) in [
            (MediaKind::ScreenFrame, 7, &b"a picture"[..]),
            (MediaKind::AudioIn, 1, &[1, 0, 254, 255][..]),
        ] {
            let Some(Message::Media(message)) = brain.recv().await else {
                panic!("a {kind:?}")
            };
            let (got, _, seq, payload) = media::decode(&message).unwrap();
            assert_eq!((got, seq, payload), (kind, number, content));
        }
    }
}
