//! Gemini Live over Google's Interactions API, where the model listens while
//! it speaks.

use std::collections::HashMap;
use std::time::Duration;

use freefall_http::image::{Base64, MIME};
use serde_json::{Value, json};

use super::{Brief, Signal, Wire, call, functions, google, problem, sound, voice, words};
use crate::service::{Event, Facts, Input};

const RATE: u32 = 16_000;
/// It speaks these messages too, but takes turns like any other model.
const TAKES_TURNS: &str = "gemini-live-1";

pub struct Interactions {
    create: Value,
    /// The conversation, once there is one.
    id: Option<String>,
    duplex: bool,
    /// What the user said so far, by transcript.
    said: HashMap<String, String>,
}

impl Interactions {
    pub fn new(brief: &Brief<'_>) -> Interactions {
        let create = json!({
            "event_type": "interaction.create",
            "model": brief.model,
            "store": false,
            "generation_config": {
                "audio_config": {"input_stream": format!("audio/pcm;rate={RATE}")},
                "thinking_level": "low",
            },
            "system_instruction": brief.instructions,
            "tools": functions(brief.tools),
        });
        Interactions {
            create,
            id: None,
            duplex: !brief.model.starts_with(TAKES_TURNS),
            said: HashMap::new(),
        }
    }

    pub fn url(base_url: &str) -> String {
        let (host, version) = google(base_url);
        format!("{host}/{version}/interactions/live")
    }

    fn event(&mut self, event: &Value) -> Vec<Signal> {
        let one = match event["event_type"].as_str().unwrap_or_default() {
            "interaction.created" | "interaction.connected" => {
                self.id = words(&event["interaction_id"]).or(self.id.take());
                Some(Signal::Ready)
            }
            "interaction.completed" | "interaction.cancelled" | "interaction.canceled" => Some(Signal::Over),
            "output.audio.append" => voice(&event["data"]).map(Signal::Event),
            "output.interrupted" => Some(Event::Interrupted.into()),
            "function_call" => {
                let id = event.get("call_id").unwrap_or(&event["id"]);
                Some(call(id, &event["name"], &event["arguments"]).into())
            }
            "step.start" => {
                let step = &event["step"];
                (step["type"] == "function_call").then(|| call(&step["id"], &step["name"], &step["arguments"]).into())
            }
            "error" => Some(problem(event).into()),
            _ => return self.transcript(event).into_iter().map(Signal::Event).collect(),
        };
        one.into_iter().collect()
    }

    fn transcript(&mut self, event: &Value) -> Vec<Event> {
        let id = words(&event["transcript_id"]).unwrap_or_default();
        // Only the start always says who speaks.
        let by_user = event
            .get("source")
            .map_or(self.said.contains_key(&id), |who| who == "user");
        match event["event_type"].as_str().unwrap_or_default() {
            "output.transcript.start" if by_user => {
                self.said.insert(id, String::new());
                vec![Event::Talking(true)]
            }
            "output.transcript.delta" if event["transcription_type"] != "interim" => {
                let Some(words) = words(&event["text"]) else {
                    return vec![];
                };
                if !by_user {
                    return vec![Event::Said(words)];
                }
                self.said.entry(id).or_default().push_str(&words);
                vec![Event::Heard { words, complete: false }]
            }
            "output.transcript.stop" if by_user => {
                let words = self.said.remove(&id).filter(|words| !words.is_empty());
                let all = words.map(|words| Event::Heard { words, complete: true });
                all.into_iter().chain([Event::Talking(false)]).collect()
            }
            "output.transcript.stop" => vec![Event::Finished],
            _ => vec![],
        }
    }
}

impl Wire for Interactions {
    fn facts(&self) -> Facts {
        Facts {
            fps: 1.0,
            burst_fps: 1.0,
            kept: None,
            longest_side: Some(1280),
            duplex: self.duplex,
            follows_playback: !self.duplex,
            ready_within: Some(Duration::from_secs(30)),
            // Without a sound that never stops the model stops too.
            silence_after: Some(Duration::from_millis(100)),
        }
    }

    fn hello(&mut self) -> Value {
        match &self.id {
            Some(id) => json!({"event_type": "interaction.connect", "id": id}),
            None => self.create.clone(),
        }
    }

    fn write(&mut self, input: &Input) -> Vec<Value> {
        let message = match input {
            Input::Sound(samples) => json!({"event_type": "input.audio.append", "data": sound(samples, RATE)}),
            Input::Screen(shot) => json!({
                "event_type": "input.video.append",
                "mime_type": MIME,
                "stream_id": "screen",
                "data": Base64(&shot.frame),
            }),
            // The service refuses text while the model listens and speaks at once.
            Input::Note(_) if self.duplex => return vec![],
            Input::Note(text) => json!({"event_type": "input", "content": [{"type": "text", "text": text}]}),
            Input::Result { id, tool, result } => {
                let mut answer =
                    json!({"event_type": "function_result", "call_id": id, "name": tool, "result": result});
                if result["ok"] == false {
                    answer["is_error"] = true.into();
                }
                answer
            }
        };
        vec![message]
    }

    fn read(&mut self, message: &Value) -> Vec<Signal> {
        match message["events"].as_array() {
            Some(events) => events.iter().flat_map(|event| self.event(event)).collect(),
            None => self.event(message),
        }
    }

    fn goes_on(&self) -> bool {
        self.id.is_some()
    }

    fn goodbye(&self) -> Option<Value> {
        Some(json!({"event_type": "interaction.complete"}))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::testing::{brief, call, events, heard, loud, read, result, said, shot};
    use super::*;
    use crate::service::Event;

    fn duplex() -> Interactions {
        Interactions::new(&brief("gemini-live-duplex-1"))
    }

    #[test]
    fn asks_for_a_conversation_that_google_does_not_keep() {
        assert_eq!(
            Interactions::url("https://generativelanguage.googleapis.com/v1beta"),
            "https://generativelanguage.googleapis.com/v1beta/interactions/live"
        );
        assert_eq!(
            duplex().hello(),
            json!({
                "event_type": "interaction.create",
                "model": "gemini-live-duplex-1",
                "store": false,
                "generation_config": {
                    "audio_config": {"input_stream": "audio/pcm;rate=16000"},
                    "thinking_level": "low",
                },
                "system_instruction": "be brief",
                "tools": [
                    {"type": "function", "name": "act", "description": "Do it", "parameters": {"type": "object"}},
                ],
            })
        );
    }

    #[test]
    fn writes_sound_at_16_khz_the_screen_and_results() {
        let mut duplex = duplex();
        let sound = duplex.write(&loud()).remove(0);
        assert_eq!(sound["event_type"], "input.audio.append");
        assert_eq!(heard(&sound["data"]), [1000; 640]);
        let answer = |id: &str, result: Value| json!({"event_type": "function_result", "call_id": id, "name": "act", "result": result});
        let (done, denied) = (json!({"ok": true}), json!({"ok": false, "error": "denied: risk"}));
        let mut failed = answer("c2", denied.clone());
        failed["is_error"] = true.into();
        for (input, message) in [
            (
                shot(None),
                json!({
                    "event_type": "input.video.append", "mime_type": "image/jpeg", "stream_id": "screen",
                    "data": "/9hqcGVn",
                }),
            ),
            (result("c1", done.clone()), answer("c1", done)),
            (result("c2", denied), failed),
        ] {
            assert_eq!(duplex.write(&input), [message]);
        }
    }

    #[test]
    fn a_model_that_listens_while_it_speaks_reads_no_notes() {
        let note = || Input::Note("it ended".into());
        assert!(duplex().facts().duplex);
        assert!(duplex().write(&note()).is_empty());
        let mut turns = Interactions::new(&brief("gemini-live-1"));
        assert!(!turns.facts().duplex);
        assert_eq!(
            turns.write(&note()),
            [json!({"event_type": "input", "content": [{"type": "text", "text": "it ended"}]})]
        );
    }

    #[test]
    fn reads_what_is_said_and_wanted() {
        let start = |id: &str, source: &str| json!({"event_type": "output.transcript.start", "transcript_id": id, "source": source});
        let more =
            |id: &str, text: &str| json!({"event_type": "output.transcript.delta", "transcript_id": id, "text": text});
        let stop = |id: &str| json!({"event_type": "output.transcript.stop", "transcript_id": id});
        let mut guess = more("u1", "Op");
        guess["transcription_type"] = "interim".into();
        let lines = json!({"lines": ["click @\"Safari\""]});
        let read = events(
            &mut duplex(),
            [
                start("u1", "user"),
                guess,
                more("u1", " Open"),
                more("u1", " Safari"),
                // Both talk at once.
                start("m1", "model"),
                more("m1", " Opening Safari..."),
                stop("u1"),
                json!({"event_type": "output.audio.append", "data": "YWI="}),
                json!({"event_type": "function_call", "call_id": "c1", "name": "act", "arguments": lines}),
                json!({"event_type": "function_call", "id": "c2", "name": "find", "arguments": "{\"target\": \"field\"}"}),
                json!({"event_type": "step.start", "step": {"type": "function_call", "id": "c3", "name": "task"}}),
                json!({"event_type": "step.start", "step": {"type": "thought"}}),
                stop("m1"),
                json!({"event_type": "output.interrupted"}),
                json!({"event_type": "interaction.requires_reconnection"}),
            ],
        );
        let more = |words: &str, complete| Event::Heard {
            words: words.into(),
            complete,
        };
        assert_eq!(
            read,
            [
                Event::Talking(true),
                more(" Open", false),
                more(" Safari", false),
                said(" Opening Safari..."),
                more(" Open Safari", true),
                Event::Talking(false),
                Event::Voice(b"ab".into()),
                call("c1", "act", lines),
                call("c2", "find", json!({"target": "field"})),
                call("c3", "task", json!({})),
                Event::Finished,
                Event::Interrupted,
            ]
        );
    }

    #[test]
    fn an_error_says_what_is_wrong_and_no_key() {
        let key = format!("AIza{}", "x".repeat(35));
        let error = json!({"code": "PERMISSION_DENIED", "message": format!("bad {key}")});
        assert_eq!(
            events(&mut duplex(), [json!({"event_type": "error", "error": error})]),
            [Event::Problem("bad [redacted] (PERMISSION_DENIED)".into())]
        );
    }

    #[test]
    fn goes_on_with_the_same_conversation_until_it_is_over() {
        let mut duplex = duplex();
        assert!(!duplex.goes_on());
        let created = json!({"event_type": "interaction.created", "interaction_id": "int_1"});
        let early = json!({"event_type": "output.audio.append", "data": "YWI="});
        assert_eq!(
            read(&mut duplex, [json!({"events": [created, early]})]),
            [Signal::Ready, Event::Voice(b"ab".into()).into()]
        );
        for _ in 0..2 {
            assert!(duplex.goes_on());
            assert_eq!(
                duplex.hello(),
                json!({"event_type": "interaction.connect", "id": "int_1"})
            );
            let connected = json!({"event_type": "interaction.connected"});
            assert_eq!(read(&mut duplex, [connected]), [Signal::Ready]);
        }
        for end in ["interaction.completed", "interaction.cancelled", "interaction.canceled"] {
            assert_eq!(read(&mut duplex, [json!({"event_type": end})]), [Signal::Over]);
        }
        assert_eq!(duplex.goodbye(), Some(json!({"event_type": "interaction.complete"})));
    }
}
