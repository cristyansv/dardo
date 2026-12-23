//! What the user says and wants, on its way to the brain.

use freefall_protocol::brain::{
    AnswerInsert, ConfirmReply, DrawEvent, Empty, InputAudioEnd, InputNack, InputTextAppend, LiveStart, MemorySet,
    Point, RecordSet,
};
use freefall_protocol::{NackScope, ev};

use super::Session;

impl Session {
    /// Something the user typed. `replay`: from the list of old tasks, which
    /// are not always in their words.
    pub fn ask(&self, text: String, replay: bool) {
        self.append(InputTextAppend {
            text,
            replay: replay.then_some(true),
            spoken: None,
        });
    }

    /// What the user said, when the app recognized it by itself.
    pub fn ask_as_spoken(&self, text: String) {
        self.append(InputTextAppend {
            text,
            replay: None,
            spoken: Some(true),
        });
    }

    fn append(&self, text: InputTextAppend) {
        self.wire.tell(ev::INPUT_TEXT_APPEND, &text);
    }

    /// What the microphone hears, at 24 kHz.
    pub fn hear(&self, sound: &[i16]) {
        self.wire.hear(sound);
    }

    /// The user has let go of the talk keys. What they mean by "this" is
    /// where the pointer is.
    pub fn end_of_speech(&self) {
        let pointer = self.devices.desk.pointer();
        let pointer = Some(Point {
            x: pointer.x,
            y: pointer.y,
        });
        self.wire.tell(ev::INPUT_AUDIO_END, &InputAudioEnd { pointer });
    }

    /// `speaks`: the model answers with its voice.
    pub fn start_live(&self, speaks: bool) {
        let live = LiveStart {
            provider: None,
            speak: Some(speaks),
        };
        self.wire.tell(ev::LIVE_START, &live);
    }

    pub fn stop_live(&self) {
        self.wire.tell(ev::LIVE_STOP, &Empty {});
    }

    /// What the brain knows about the user.
    pub fn remember(&self, text: String) {
        self.wire.tell(ev::MEMORY_SET, &MemorySet { text });
    }

    /// Whether they want it kept what they ask for and what came of it. The
    /// brain writes it, and drops what there is when they do not.
    pub fn record(&self, on: bool) {
        self.wire.tell(ev::RECORD_SET, &RecordSet { on });
    }

    /// Writes the answer where the user is writing.
    pub fn insert(&self, text: String) {
        // While something else is at work, it is refused.
        if self.label.get().is_rest() {
            self.devices.hands.forget();
        }
        self.wire.tell(ev::ANSWER_INSERT, &AnswerInsert { text });
    }

    /// Something happened to the drawings that are on the screen.
    pub fn drawings_changed(&self, event: &DrawEvent) {
        self.wire.tell(ev::DRAW_EVENT, event);
    }

    /// What the user says to the question there is.
    pub fn answer(&self, approved: bool) {
        let Some(question) = self.question.take() else { return };
        if let Some(line) = question.line {
            self.worker.was_asked(line, question.since);
        }
        let confirm_id = question.id;
        self.wire
            .tell(ev::CONFIRM_REPLY, &ConfirmReply { confirm_id, approved });
    }

    /// The user takes over from the agent, or, with Esc, stops everything.
    pub fn stop(&self, scope: NackScope) {
        let stopped = InputNack {
            scope,
            cmd_ids: vec![],
            released: self.held(),
        };
        self.wire.tell(ev::INPUT_NACK, &stopped);
        self.stopping.set(!self.label.get().is_rest());
        self.rest();
    }

    /// Nothing of the session goes on and nothing stays held.
    pub async fn close(&self) {
        self.worker.stop();
        self.devices.hands.let_go().await;
    }
}
