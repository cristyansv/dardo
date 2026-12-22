//! OpenAI Realtime.

use std::mem::{replace, take};

use freefall_http::image::DataUrl;
use serde_json::{Value, json};
use url::Url;

use super::{Brief, Signal, Wire, call, functions, problem, sound, voice, words};
use crate::service::{Event, Facts, Input, Shot};

const RATE: u32 = 24_000;
/// All screenshots of the conversation are billed again with every reply.
const KEPT: usize = 2;
/// Of the error when a reply is under way already.
const BUSY: &str = "conversation_already_has_active_response";

pub struct OpenAi {
    session: Value,
    shown: Shown,
    replies: Replies,
}

impl OpenAi {
    pub fn new(brief: &Brief<'_>) -> OpenAi {
        let session = json!({
            "type": "realtime",
            "instructions": brief.instructions,
            "output_modalities": [if brief.speak { "audio" } else { "text" }],
            "audio": {"input": {
                "format": {"type": "audio/pcm", "rate": RATE},
                "turn_detection": {
                    "type": "server_vad",
                    "silence_duration_ms": brief.silence_ms,
                    "create_response": true,
                    "interrupt_response": true,
                },
                "transcription": {"model": "gpt-4o-mini-transcribe"},
            }},
            "tools": functions(brief.tools),
            "tool_choice": "auto",
        });
        OpenAi {
            session,
            shown: Shown::new(KEPT),
            replies: Replies::default(),
        }
    }

    pub fn url(base_url: &str, model: &str) -> String {
        Url::parse_with_params(&format!("{base_url}/realtime"), [("model", model)])
            .expect("the settings check their addresses")
            .into()
    }

    /// What a message means that is not a call.
    pub(super) fn follow(&mut self, message: &Value) -> Vec<Signal> {
        let events = events(message).into_iter().map(Signal::Event);
        let next = self.replies.follow(message).map(Signal::Say);
        events.chain(next).collect()
    }

    fn screenshot(&mut self, shot: &Shot) -> Vec<Value> {
        let (id, gone) = self.shown.add(shot.part.is_none());
        let words = shot.part.iter().map(|part| json!({"type": "input_text", "text": part}));
        let image = json!({"type": "input_image", "image_url": DataUrl(&shot.frame)});
        let content: Vec<_> = words.chain([image]).collect();
        // The new one is there before an old one goes, so the model always has one.
        let new = item(json!({"id": id, "type": "message", "role": "user", "content": content}));
        let gone = gone
            .into_iter()
            .map(|id| json!({"type": "conversation.item.delete", "item_id": id}));
        [new].into_iter().chain(gone).collect()
    }
}

impl Wire for OpenAi {
    fn facts(&self) -> Facts {
        Facts {
            fps: 0.5,
            // Mostly small parts, and only the last few screenshots are kept.
            burst_fps: 2.5,
            kept: Some(KEPT),
            longest_side: None,
            duplex: false,
            follows_playback: false,
            ready_within: None,
            silence_after: None,
        }
    }

    fn hello(&mut self) -> Value {
        json!({"type": "session.update", "session": self.session})
    }

    fn write(&mut self, input: &Input) -> Vec<Value> {
        let item = match input {
            Input::Sound(samples) => {
                return vec![json!({"type": "input_audio_buffer.append", "audio": sound(samples, RATE)})];
            }
            Input::Screen(shot) => return self.screenshot(shot),
            Input::Note(text) => {
                let content = json!([{"type": "input_text", "text": text}]);
                item(json!({"type": "message", "role": "user", "content": content}))
            }
            Input::Result { id, result, .. } => {
                item(json!({"type": "function_call_output", "call_id": id, "output": result.to_string()}))
            }
        };
        [item].into_iter().chain(self.replies.ask()).collect()
    }

    fn read(&mut self, message: &Value) -> Vec<Signal> {
        // The arguments of a call also end when the call is broken off.
        let wanted = &message["item"];
        let complete = message["type"] == "response.output_item.done"
            && wanted["type"] == "function_call"
            && wanted["status"] == "completed";
        let call = complete.then(|| call(&wanted["call_id"], &wanted["name"], &wanted["arguments"]));
        call.into_iter()
            .map(Signal::Event)
            .chain(self.follow(message))
            .collect()
    }
}

fn item(item: Value) -> Value {
    json!({"type": "conversation.item.create", "item": item})
}

/// Qwen calls three of them by the names that OpenAI gave up.
fn events(message: &Value) -> Vec<Event> {
    let more = || words(&message["delta"]);
    let event = match message["type"].as_str().unwrap_or_default() {
        "input_audio_buffer.speech_started" => Some(Event::Talking(true)),
        "input_audio_buffer.speech_stopped" => Some(Event::Talking(false)),
        "conversation.item.input_audio_transcription.delta" => {
            more().map(|words| Event::Heard { words, complete: false })
        }
        "conversation.item.input_audio_transcription.completed" => {
            // There are none in a noise.
            let words = words(&message["transcript"]).unwrap_or_default();
            Some(Event::Heard { words, complete: true })
        }
        "response.output_text.delta"
        | "response.output_audio_transcript.delta"
        | "response.text.delta"
        | "response.audio_transcript.delta" => more().map(Event::Said),
        "response.output_audio.delta" | "response.audio.delta" => voice(&message["delta"]),
        "response.done" => {
            let reply = &message["response"];
            let cut_off = (reply["status"] == "cancelled").then_some(Event::Interrupted);
            let failed = (reply["status"] == "failed").then(|| problem(&reply["status_details"]));
            return cut_off.into_iter().chain([Event::Finished]).chain(failed).collect();
        }
        "error" if message["error"]["code"] != BUSY => Some(problem(message)),
        _ => None,
    };
    event.into_iter().collect()
}

/// The service writes one reply at a time and refuses to begin another one
/// meanwhile.
#[derive(Default)]
struct Replies {
    under_way: bool,
    /// Something came that the reply under way may not know of.
    owed: bool,
}

impl Replies {
    /// There is something to answer. What to say to get it answered now.
    fn ask(&mut self) -> Option<Value> {
        self.owed = replace(&mut self.under_way, true);
        (!self.owed).then(|| json!({"type": "response.create"}))
    }

    /// The service may have begun or ended one. What to say then.
    fn follow(&mut self, message: &Value) -> Option<Value> {
        match message["type"].as_str()? {
            "response.created" => self.under_way = true,
            "response.done" => {
                self.under_way = false;
                // The user interrupted it. The service answers all there is
                // once they have finished.
                let answers_anyway = message["response"]["status"] == "cancelled";
                if take(&mut self.owed) && !answers_anyway {
                    return self.ask();
                }
            }
            "error" if message["error"]["code"] == BUSY => {
                (self.under_way, self.owed) = (true, true);
            }
            // It may have been about the reply.
            "error" => self.under_way = false,
            _ => {}
        }
        None
    }
}

/// The screenshots in the conversation.
struct Shown {
    kept: usize,
    ids: Vec<String>,
    /// So many of the last ones show only what had changed.
    parts: usize,
    count: usize,
}

impl Shown {
    fn new(kept: usize) -> Shown {
        Shown {
            kept,
            ids: Vec::new(),
            parts: 0,
            count: 0,
        }
    }

    /// The name of one more, and those that have to go for it, in that order.
    fn add(&mut self, whole: bool) -> (String, Vec<String>) {
        let gone = if whole && self.parts > 0 {
            // The parts first: without the whole screen under them they mean nothing.
            self.ids.drain(..).rev().collect()
        } else {
            let too_many = (self.ids.len() + 1).saturating_sub(self.kept);
            self.ids.drain(..too_many).collect()
        };
        self.count += 1;
        self.parts = if whole { 0 } else { self.parts + 1 };
        let id = format!("img_{:06}", self.count);
        self.ids.push(id.clone());
        (id, gone)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::testing::{brief, call, events, heard, loud, result, said, shot};
    use super::*;
    use crate::service::Event;

    fn openai() -> OpenAi {
        OpenAi::new(&brief("gpt-realtime-2.1"))
    }

    #[test]
    fn asks_for_words_or_for_the_voice() {
        assert_eq!(
            OpenAi::url("https://api.openai.com/v1", "gpt realtime&x"),
            "https://api.openai.com/v1/realtime?model=gpt+realtime%26x"
        );
        for (speak, modality) in [(false, "text"), (true, "audio")] {
            let brief = Brief {
                speak,
                ..brief("gpt-realtime-2.1")
            };
            assert_eq!(
                OpenAi::new(&brief).hello(),
                json!({"type": "session.update", "session": {
                    "type": "realtime",
                    "instructions": "be brief",
                    "output_modalities": [modality],
                    "audio": {"input": {
                        "format": {"type": "audio/pcm", "rate": 24000},
                        "turn_detection": {
                            "type": "server_vad",
                            "silence_duration_ms": 300,
                            "create_response": true,
                            "interrupt_response": true,
                        },
                        "transcription": {"model": "gpt-4o-mini-transcribe"},
                    }},
                    "tools": [
                        {"type": "function", "name": "act", "description": "Do it", "parameters": {"type": "object"}},
                    ],
                    "tool_choice": "auto",
                }})
            );
        }
    }

    #[test]
    fn asks_for_a_reply_after_a_note_and_a_result() {
        let sound = openai().write(&loud()).remove(0);
        assert_eq!(sound["type"], "input_audio_buffer.append");
        assert_eq!(heard(&sound["audio"]), [1000; 960]);
        for (input, item) in [
            (
                Input::Note("it ended".into()),
                json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "it ended"}]}),
            ),
            (
                result("c1", json!({"ok": true})),
                json!({"type": "function_call_output", "call_id": "c1", "output": "{\"ok\":true}"}),
            ),
        ] {
            assert_eq!(
                openai().write(&input),
                [
                    json!({"type": "conversation.item.create", "item": item}),
                    json!({"type": "response.create"}),
                ]
            );
        }
    }

    #[test]
    fn asks_for_one_reply_at_a_time_and_leaves_no_result_without_one() {
        let mut openai = openai();
        let ask = || json!({"type": "response.create"});
        let asks = |openai: &mut OpenAi| {
            let messages = openai.write(&result("c1", json!({"ok": true})));
            messages.len() == 2 && messages[1] == ask()
        };
        let hears = |openai: &mut OpenAi, message: Value| -> Vec<Signal> {
            let signals = openai.read(&message).into_iter();
            signals.filter(|signal| matches!(signal, Signal::Say(_))).collect()
        };
        let done = |status: &str| json!({"type": "response.done", "response": {"status": status}});
        let error = |code: &str| json!({"type": "error", "error": {"code": code}});
        // Two results in a row: the reply that was asked for may not know the second.
        assert!(asks(&mut openai) && !asks(&mut openai));
        assert_eq!(hears(&mut openai, json!({"type": "response.created"})), []);
        assert_eq!(hears(&mut openai, done("completed")), [Signal::Say(ask())]);
        assert_eq!(hears(&mut openai, done("completed")), []);
        // The service began one by itself, after the user spoke.
        hears(&mut openai, json!({"type": "response.created"}));
        assert!(!asks(&mut openai));
        // It will do that again after they interrupted it.
        assert_eq!(hears(&mut openai, done("cancelled")), []);
        assert!(asks(&mut openai));
        // It did not reply, or did not because of another reply.
        hears(&mut openai, error("rate_limit_exceeded"));
        assert!(asks(&mut openai));
        assert_eq!(openai.read(&error(BUSY)), []);
        assert_eq!(hears(&mut openai, done("completed")), [Signal::Say(ask())]);
        // An error about something else changes nothing.
        assert!(!asks(&mut openai));
        hears(&mut openai, error("item_not_found"));
        assert_eq!(hears(&mut openai, done("completed")), [Signal::Say(ask())]);
    }

    #[test]
    fn a_reply_that_failed_says_why() {
        let error = json!({"type": "insufficient_quota", "code": "insufficient_quota", "message": "No credit left"});
        let details = json!({"type": "failed", "error": error});
        let failed = json!({"type": "response.done", "response": {"status": "failed", "status_details": details}});
        assert_eq!(
            events(&mut openai(), [failed]),
            [
                Event::Finished,
                Event::Problem("No credit left (insufficient_quota)".into())
            ]
        );
    }

    #[test]
    fn a_part_of_the_screen_comes_with_words_about_it() {
        let mut openai = openai();
        let image = json!({"type": "input_image", "image_url": "data:image/jpeg;base64,/9hqcGVn"});
        for (part, id, content) in [
            (None, "img_000001", json!([image])),
            (
                Some("Screen update"),
                "img_000002",
                json!([{"type": "input_text", "text": "Screen update"}, image]),
            ),
        ] {
            let item = json!({"id": id, "type": "message", "role": "user", "content": content});
            assert_eq!(
                openai.write(&shot(part)),
                [json!({"type": "conversation.item.create", "item": item})]
            );
        }
        let deleted: Vec<_> = openai.write(&shot(None)).split_off(1);
        assert_eq!(
            deleted,
            ["img_000002", "img_000001"].map(|id| json!({"type": "conversation.item.delete", "item_id": id}))
        );
    }

    #[test]
    fn a_part_never_outlives_its_whole_screen() {
        // Which screenshots are whole when so many are kept.
        for (kept, whole) in [(1, "11111"), (2, "10110"), (3, "10010")] {
            let mut shown = Shown::new(kept);
            let mut there: Vec<(String, bool)> = Vec::new();
            for whole in whole.chars().map(|c| c == '1') {
                let (id, gone) = shown.add(whole);
                assert!(there.len() <= kept, "{kept}");
                there.push((id, whole));
                for id in gone {
                    there.retain(|(there, _)| *there != id);
                    assert!(there[0].1, "{kept}: {there:?}");
                }
            }
            assert!(there.len() <= kept && there[0].1, "{kept}: {there:?}");
        }
    }

    #[test]
    fn a_call_counts_only_when_it_is_complete() {
        let wanted = |id: &str, status: &str| {
            let fields = json!({"call_id": id, "name": "say", "arguments": "{\"text\":\"hello\"}"});
            let mut done = fields.clone();
            done["type"] = "response.function_call_arguments.done".into();
            let mut item = fields;
            item["type"] = "function_call".into();
            item["status"] = status.into();
            [done, json!({"type": "response.output_item.done", "item": item})]
        };
        let end = |status: &str| json!({"type": "response.done", "response": {"status": status}});
        let messages = wanted("c1", "completed")
            .into_iter()
            .chain(wanted("c2", "incomplete"))
            .chain([end("cancelled")])
            .chain(wanted("c3", "completed"))
            .chain([end("completed")]);
        let hello = |id: &str| call(id, "say", json!({"text": "hello"}));
        assert_eq!(
            events(&mut openai(), messages),
            [
                hello("c1"),
                Event::Interrupted,
                Event::Finished,
                hello("c3"),
                Event::Finished
            ]
        );
    }

    #[test]
    fn reads_what_is_said() {
        let input = |kind: &str| format!("conversation.item.input_audio_transcription.{kind}");
        let heard = |words: &str, complete| Event::Heard {
            words: words.into(),
            complete,
        };
        let messages = [
            json!({"type": "session.created"}),
            json!({"type": "input_audio_buffer.speech_started"}),
            json!({"type": "input_audio_buffer.speech_stopped"}),
            json!({"type": input("delta"), "delta": "open "}),
            json!({"type": input("completed"), "transcript": "open safari"}),
            json!({"type": "response.output_text.delta", "delta": "Well, "}),
            json!({"type": "response.output_audio_transcript.delta", "delta": "yes"}),
            json!({"type": "response.output_audio.delta", "delta": "YWI="}),
        ];
        assert_eq!(
            events(&mut openai(), messages),
            [
                Event::Talking(true),
                Event::Talking(false),
                heard("open ", false),
                heard("open safari", true),
                said("Well, "),
                said("yes"),
                Event::Voice(b"ab".into()),
            ]
        );
        let error = json!({"type": "error", "error": {"code": "rate_limit_exceeded", "message": "slow down"}});
        assert_eq!(
            events(&mut openai(), [error]),
            [Event::Problem("slow down (rate_limit_exceeded)".into())]
        );
    }
}
