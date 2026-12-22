//! Qwen Omni, which speaks almost like OpenAI Realtime.

use std::mem::replace;

use freefall_http::image::Base64;
use freefall_kernel::ToolSpec;
use serde_json::{Value, json};

use super::openai::OpenAi;
use super::{Brief, SILENCE, Signal, Wire, call, sound};
use crate::service::{Facts, Input};

const RATE: u32 = 16_000;

pub struct Qwen {
    session: Value,
    /// For all that is the same.
    openai: OpenAi,
    heard_something: bool,
}

impl Qwen {
    pub fn new(brief: &Brief<'_>) -> Qwen {
        let session = json!({
            "modalities": if brief.speak { json!(["text", "audio"]) } else { json!(["text"]) },
            "instructions": brief.instructions,
            "input_audio_format": "pcm",
            "turn_detection": {"type": "server_vad", "silence_duration_ms": brief.silence_ms},
            "input_audio_transcription": {"model": "qwen3-asr-flash-realtime"},
            "tools": brief.tools.iter().map(tool).collect::<Vec<_>>(),
        });
        Qwen {
            session,
            openai: OpenAi::new(brief),
            heard_something: false,
        }
    }
}

impl Wire for Qwen {
    fn facts(&self) -> Facts {
        Facts {
            fps: 1.0,
            // The service takes no more.
            burst_fps: 2.0,
            kept: None,
            longest_side: Some(1280),
            ..self.openai.facts()
        }
    }

    fn hello(&mut self) -> Value {
        json!({"type": "session.update", "session": self.session})
    }

    fn write(&mut self, input: &Input) -> Vec<Value> {
        match input {
            Input::Sound(samples) => {
                self.heard_something = true;
                vec![hears(samples)]
            }
            Input::Screen(shot) => {
                // The service refuses a picture that comes before any sound.
                let first = (!replace(&mut self.heard_something, true)).then(|| hears(&SILENCE));
                let sees = json!({"type": "input_image_buffer.append", "image": Base64(&shot.frame)});
                first.into_iter().chain([sees]).collect()
            }
            input => self.openai.write(input),
        }
    }

    fn read(&mut self, message: &Value) -> Vec<Signal> {
        let complete = message["type"] == "response.function_call_arguments.done";
        let call = complete.then(|| call(&message["call_id"], &message["name"], &message["arguments"]));
        call.into_iter()
            .map(Signal::Event)
            .chain(self.openai.follow(message))
            .collect()
    }
}

fn hears(samples: &[i16]) -> Value {
    json!({"type": "input_audio_buffer.append", "audio": sound(samples, RATE)})
}

fn tool(tool: &ToolSpec) -> Value {
    json!({"type": "function", "function": {
        "name": tool.name, "description": tool.description, "parameters": tool.parameters,
    }})
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::testing::{brief, call, events, heard, loud, said, shot};
    use super::*;
    use crate::service::Event;

    fn qwen() -> Qwen {
        Qwen::new(&brief("qwen3.8-omni-flash-realtime"))
    }

    #[test]
    fn asks_for_words_or_for_the_voice() {
        for (speak, modalities) in [(false, json!(["text"])), (true, json!(["text", "audio"]))] {
            let brief = Brief {
                speak,
                ..brief("qwen3.8-omni-flash-realtime")
            };
            assert_eq!(
                Qwen::new(&brief).hello(),
                json!({"type": "session.update", "session": {
                    "modalities": modalities,
                    "instructions": "be brief",
                    "input_audio_format": "pcm",
                    "turn_detection": {"type": "server_vad", "silence_duration_ms": 300},
                    "input_audio_transcription": {"model": "qwen3-asr-flash-realtime"},
                    "tools": [{"type": "function", "function": {
                        "name": "act", "description": "Do it", "parameters": {"type": "object"},
                    }}],
                }})
            );
        }
    }

    #[test]
    fn hears_at_16_khz_and_sees_a_film() {
        let mut qwen = qwen();
        let sound = qwen.write(&loud()).remove(0);
        assert_eq!(sound["type"], "input_audio_buffer.append");
        assert_eq!(heard(&sound["audio"]), [1000; 640]);
        assert_eq!(
            qwen.write(&shot(None)),
            [json!({"type": "input_image_buffer.append", "image": "/9hqcGVn"})]
        );
    }

    #[test]
    fn hears_something_before_it_sees_anything() {
        let mut qwen = qwen();
        let messages = qwen.write(&shot(None));
        let kinds: Vec<_> = messages.iter().map(|message| &message["type"]).collect();
        assert_eq!(kinds, ["input_audio_buffer.append", "input_image_buffer.append"]);
        assert_eq!(heard(&messages[0]["audio"]), [0; 1600]);
        assert_eq!(qwen.write(&shot(None)).len(), 1);
    }

    #[test]
    fn a_call_comes_when_its_arguments_are_done() {
        let args = "{\"text\":\"hi\"}";
        let item = json!({"type": "function_call", "status": "completed", "call_id": "c1", "arguments": args});
        let messages = [
            json!({
                "type": "response.function_call_arguments.done", "call_id": "c1", "name": "say", "arguments": args,
            }),
            json!({"type": "response.output_item.done", "item": item}),
        ];
        assert_eq!(
            events(&mut qwen(), messages),
            [call("c1", "say", json!({"text": "hi"}))]
        );
    }

    #[test]
    fn reads_the_names_that_the_service_documents() {
        let transcribed = "conversation.item.input_audio_transcription.completed";
        let messages = [
            json!({"type": "input_audio_buffer.speech_started"}),
            json!({"type": transcribed, "transcript": "Hello."}),
            json!({"type": "response.text.delta", "delta": "Hi"}),
            json!({"type": "response.audio_transcript.delta", "delta": " there"}),
            json!({"type": "response.audio.delta", "delta": "YWI="}),
            json!({"type": "response.done", "response": {"status": "completed"}}),
        ];
        assert_eq!(
            events(&mut qwen(), messages),
            [
                Event::Talking(true),
                Event::Heard {
                    words: "Hello.".into(),
                    complete: true
                },
                said("Hi"),
                said(" there"),
                Event::Voice(b"ab".into()),
                Event::Finished,
            ]
        );
    }
}
