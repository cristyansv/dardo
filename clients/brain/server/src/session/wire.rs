//! What goes to the app, in the order it was said.

use std::cell::Cell;

use freefall_kernel::SessionClock;
use freefall_kernel::connection::Message;
use freefall_protocol::brain::encode_brain;
use freefall_protocol::media::{MediaKind, encode};
use freefall_protocol::{ErrorEvent, LabelUpdated, ev};
use serde::Serialize;
use tokio::sync::mpsc::UnboundedSender;

/// What the agent is doing, in the app's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label {
    /// Nothing, whether or not a microphone is open.
    Listening,
    Thinking,
    Working,
    Asking,
    Paused,
}

impl Label {
    pub fn as_str(self) -> &'static str {
        match self {
            Label::Listening => "Listening",
            Label::Thinking => "Thinking",
            Label::Working => "Working",
            Label::Asking => "Waiting for you",
            Label::Paused => "Paused",
        }
    }
}

pub struct Wire {
    session: String,
    clock: SessionClock,
    out: UnboundedSender<Message>,
    sent: Cell<u64>,
    played: Cell<u32>,
    label: Cell<Label>,
}

impl Wire {
    pub fn new(session: String, clock: SessionClock, out: UnboundedSender<Message>) -> Wire {
        Wire {
            session,
            clock,
            out,
            sent: Cell::new(0),
            played: Cell::new(0),
            label: Cell::new(Label::Listening),
        }
    }

    pub fn session(&self) -> &str {
        &self.session
    }

    pub fn tell(&self, event: &str, data: &impl Serialize) {
        let n = self.sent.get() + 1;
        self.sent.set(n);
        let text = encode_brain(event, &format!("evt_{n}"), &self.session, self.clock.now(), data)
            .expect("the brain sends its own events");
        // Nobody listens once the app is gone, and the session ends with it.
        let _ = self.out.send(Message::Text(text));
    }

    /// A piece of the model's voice.
    pub fn play(&self, sound: &[u8]) {
        let n = self.played.get() + 1;
        self.played.set(n);
        let media = encode(MediaKind::VoiceOut, self.clock.now(), n, sound);
        let _ = self.out.send(Message::Media(media));
    }

    pub fn error(&self, code: &str, message: impl Into<String>) {
        let error = ErrorEvent {
            code: code.into(),
            message: message.into(),
            speech_fallback: None,
        };
        self.tell(ev::ERROR, &error);
    }

    pub fn label(&self) -> Label {
        self.label.get()
    }

    /// The app hears it only when it is another one.
    pub fn show(&self, label: Label) {
        if self.label.replace(label) != label {
            self.tell_label();
        }
    }

    pub fn tell_label(&self) {
        let label = LabelUpdated {
            label: self.label.get().as_str().into(),
            detail: None,
        };
        self.tell(ev::LABEL_UPDATED, &label);
    }
}

#[cfg(test)]
mod tests {
    use freefall_protocol::Say;
    use serde_json::{Value, json};
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;

    #[tokio::test]
    async fn events_go_out_in_order_and_a_label_only_when_it_changes() {
        let (out, mut app) = unbounded_channel();
        let wire = Wire::new("s_1".into(), SessionClock::start(), out);
        wire.show(Label::Listening);
        wire.show(Label::Asking);
        wire.show(Label::Asking);
        wire.tell(ev::SAY, &Say { text: "hi".into() });
        wire.error("audio", "No speech heard");
        let mut heard = vec![];
        while let Ok(Message::Text(text)) = app.try_recv() {
            let event: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(event["session"], "s_1");
            heard.push((event["id"].clone(), event["type"].clone(), event["data"].clone()));
        }
        assert_eq!(
            heard,
            [
                (
                    json!("evt_1"),
                    json!("computer.label.updated"),
                    json!({"label": "Waiting for you"})
                ),
                (json!("evt_2"), json!("say"), json!({"text": "hi"})),
                (
                    json!("evt_3"),
                    json!("error"),
                    json!({"code": "audio", "message": "No speech heard"})
                ),
            ]
        );
        assert_eq!(wire.label(), Label::Asking);
    }

    #[test]
    fn talking_to_an_app_that_left_is_harmless() {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            let wire = Wire::new("s_1".into(), SessionClock::start(), unbounded_channel().0);
            wire.show(Label::Paused);
        });
    }
}
