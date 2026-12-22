//! Gemini Live, which Google calls `BidiGenerateContent`.

use std::time::Duration;

use freefall_http::image::{Base64, MIME};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{Brief, Signal, Wire, call, google, list, problem, sound, voice, words};
use crate::service::{Event, Facts, Input};

const RATE: u32 = 16_000;
/// Google keeps a conversation for so long after its connection ended.
const KEPT_FOR: Duration = Duration::from_secs(2 * 60 * 60);

pub struct Gemini {
    setup: Value,
    /// What the service gave to go on with this conversation, and until when.
    handle: Option<(String, Instant)>,
}

impl Gemini {
    pub fn new(brief: &Brief<'_>) -> Gemini {
        let tools: Vec<_> = brief
            .tools
            .iter()
            .map(|tool| json!({"name": tool.name, "description": tool.description, "parameters": tool.parameters}))
            .collect();
        let setup = json!({
            "model": format!("models/{}", brief.model),
            "generationConfig": {
                // These models answer with their voice only. Without somebody
                // to listen, the words of it are what counts.
                "responseModalities": ["AUDIO"],
                // A screenshot costs fewer tokens.
                "mediaResolution": "MEDIA_RESOLUTION_LOW",
            },
            "systemInstruction": {"parts": [{"text": brief.instructions}]},
            "tools": [{"functionDeclarations": tools}],
            "inputAudioTranscription": {},
            "outputAudioTranscription": {},
            "realtimeInputConfig": {
                "activityHandling": "START_OF_ACTIVITY_INTERRUPTS",
                "automaticActivityDetection": {"silenceDurationMs": brief.silence_ms},
            },
            // Without it a conversation with pictures soon ends.
            "contextWindowCompression": {"slidingWindow": {}},
        });
        Gemini { setup, handle: None }
    }

    pub fn url(base_url: &str) -> String {
        let (host, version) = google(base_url);
        format!("{host}/ws/google.ai.generativelanguage.{version}.GenerativeService.BidiGenerateContent")
    }

    fn handle(&self) -> Option<&str> {
        let (handle, until) = self.handle.as_ref()?;
        (Instant::now() < *until).then_some(handle)
    }
}

impl Wire for Gemini {
    fn facts(&self) -> Facts {
        Facts {
            // The service takes one a second, after an action too.
            fps: 1.0,
            burst_fps: 1.0,
            kept: None,
            longest_side: None,
            duplex: false,
            follows_playback: true,
            ready_within: Some(Duration::from_secs(60)),
            silence_after: Some(Duration::from_secs(60)),
        }
    }

    fn hello(&mut self) -> Value {
        let resumption = self.handle().map_or(json!({}), |handle| json!({"handle": handle}));
        let mut setup = self.setup.clone();
        setup["sessionResumption"] = resumption;
        json!({"setup": setup})
    }

    fn write(&mut self, input: &Input) -> Vec<Value> {
        let message = match input {
            Input::Sound(samples) => {
                let mime = format!("audio/pcm;rate={RATE}");
                json!({"realtimeInput": {"audio": {"mimeType": mime, "data": sound(samples, RATE)}}})
            }
            Input::Screen(shot) => {
                json!({"realtimeInput": {"video": {"mimeType": MIME, "data": Base64(&shot.frame)}}})
            }
            Input::Note(text) => json!({"realtimeInput": {"text": text}}),
            Input::Result { id, tool, result } => {
                json!({"toolResponse": {"functionResponses": [{"id": id, "name": tool, "response": result}]}})
            }
        };
        vec![message]
    }

    fn read(&mut self, message: &Value) -> Vec<Signal> {
        let mut signals = Vec::new();
        if message.get("setupComplete").is_some() {
            signals.push(Signal::Ready);
        }
        if let Some(handle) = words(&message["sessionResumptionUpdate"]["newHandle"]) {
            self.handle = Some((handle, Instant::now() + KEPT_FOR));
        }
        if message.get("goAway").is_some() {
            signals.push(Signal::Leaving);
        }
        signals.extend(events(message).into_iter().map(Signal::Event));
        signals
    }

    fn goes_on(&self) -> bool {
        self.handle().is_some()
    }
}

fn events(message: &Value) -> Vec<Event> {
    let mut events = Vec::new();
    events.extend(list(&message["toolCall"]["functionCalls"]).map(|c| call(&c["id"], &c["name"], &c["args"])));
    let cancelled: Vec<_> = list(&message["toolCallCancellation"]["ids"])
        .filter_map(words)
        .collect();
    if !cancelled.is_empty() {
        events.push(Event::Cancelled(cancelled));
    }
    match message["voiceActivity"]["type"].as_str() {
        Some("ACTIVITY_START") => events.push(Event::Talking(true)),
        Some("ACTIVITY_END") => events.push(Event::Talking(false)),
        _ => {}
    }
    let content = &message["serverContent"];
    let heard = &content["inputTranscription"];
    if let Some(words) = words(&heard["text"]) {
        let complete = heard["finished"] == true;
        events.push(Event::Heard { words, complete });
    }
    let cut_off = content["interrupted"] == true;
    if cut_off {
        events.push(Event::Interrupted);
    }
    for part in list(&content["modelTurn"]["parts"]).filter(|part| part["thought"] != true) {
        events.extend(voice(&part["inlineData"]["data"]));
        events.extend(words(&part["text"]).filter(|_| !cut_off).map(Event::Said));
    }
    // Words that come with the interruption are the end of what was cut off.
    events.extend(
        words(&content["outputTranscription"]["text"])
            .filter(|_| !cut_off)
            .map(Event::Said),
    );
    // The model may end a turn and go on after a tool that runs in the background.
    if content["turnComplete"] == true && content["interactionStatus"] != "IN_PROGRESS" {
        events.push(Event::Finished);
    }
    if message.get("error").is_some() {
        events.push(problem(message));
    }
    events
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;
    use tokio::time::advance;

    use super::super::testing::{brief, call, events, heard, loud, read, result, said, shot};
    use super::*;
    use crate::service::Event;

    fn gemini() -> Gemini {
        Gemini::new(&brief("gemini-live-1"))
    }

    #[test]
    fn asks_for_a_conversation_without_an_end() {
        assert_eq!(
            Gemini::url("https://generativelanguage.googleapis.com/v1beta"),
            "https://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.\
             BidiGenerateContent"
        );
        assert_eq!(
            gemini().hello(),
            json!({"setup": {
                "model": "models/gemini-live-1",
                "generationConfig": {
                    "responseModalities": ["AUDIO"],
                    "mediaResolution": "MEDIA_RESOLUTION_LOW",
                },
                "systemInstruction": {"parts": [{"text": "be brief"}]},
                "tools": [{"functionDeclarations": [
                    {"name": "act", "description": "Do it", "parameters": {"type": "object"}},
                ]}],
                "inputAudioTranscription": {},
                "outputAudioTranscription": {},
                "realtimeInputConfig": {
                    "activityHandling": "START_OF_ACTIVITY_INTERRUPTS",
                    "automaticActivityDetection": {"silenceDurationMs": 300},
                },
                "contextWindowCompression": {"slidingWindow": {}},
                "sessionResumption": {},
            }})
        );
    }

    #[test]
    fn writes_sound_at_16_khz_the_screen_notes_and_results() {
        let mut gemini = gemini();
        let sound = gemini.write(&loud()).remove(0);
        let audio = &sound["realtimeInput"]["audio"];
        assert_eq!(audio["mimeType"], "audio/pcm;rate=16000");
        assert_eq!(heard(&audio["data"]), [1000; 640]);
        for (input, message) in [
            (
                shot(None),
                json!({"realtimeInput": {"video": {"mimeType": "image/jpeg", "data": "/9hqcGVn"}}}),
            ),
            (
                Input::Note("it ended".into()),
                json!({"realtimeInput": {"text": "it ended"}}),
            ),
            (
                result("c1", json!({"ok": true})),
                json!({"toolResponse": {"functionResponses": [
                    {"id": "c1", "name": "act", "response": {"ok": true}},
                ]}}),
            ),
        ] {
            assert_eq!(gemini.write(&input), [message]);
        }
    }

    #[test]
    fn reads_what_is_said_and_wanted() {
        let args = json!({"lines": ["press enter"]});
        let read = events(
            &mut gemini(),
            [
                json!({"voiceActivity": {"type": "ACTIVITY_START"}}),
                json!({"serverContent": {"inputTranscription": {"text": "search for "}}}),
                json!({"serverContent": {"inputTranscription": {"text": "search for Jev", "finished": true}}}),
                json!({"voiceActivity": {"type": "ACTIVITY_END"}}),
                json!({"toolCall": {"functionCalls": [{"id": "c1", "name": "act", "args": args}]}}),
                json!({"toolCallCancellation": {"ids": ["c1", "c2"]}}),
                json!({"serverContent": {"modelTurn": {"parts": [
                    {"text": "Let me think", "thought": true},
                    {"inlineData": {"mimeType": "audio/pcm;rate=24000", "data": "YWI="}},
                    {"text": "Well, "},
                ]}}}),
                json!({
                    "serverContent": {"outputTranscription": {"text": "Done."}, "turnComplete": true},
                    "usageMetadata": {"promptTokenCount": 10},
                }),
            ],
        );
        assert_eq!(
            read,
            [
                Event::Talking(true),
                Event::Heard {
                    words: "search for ".into(),
                    complete: false
                },
                Event::Heard {
                    words: "search for Jev".into(),
                    complete: true
                },
                Event::Talking(false),
                call("c1", "act", args),
                Event::Cancelled(vec!["c1".into(), "c2".into()]),
                Event::Voice(b"ab".into()),
                said("Well, "),
                said("Done."),
                Event::Finished,
            ]
        );
    }

    #[test]
    fn a_reply_goes_on_while_the_model_works_in_the_background() {
        let turn = |words: &str, status: &str| {
            json!({"serverContent": {
                "outputTranscription": {"text": words}, "turnComplete": true, "interactionStatus": status,
            }})
        };
        assert_eq!(
            events(
                &mut gemini(),
                [turn("Thinking...", "IN_PROGRESS"), turn("Done.", "IDLE")]
            ),
            [said("Thinking..."), said("Done."), Event::Finished]
        );
    }

    #[test]
    fn the_tail_of_a_reply_that_was_cut_off_does_not_begin_the_next_one() {
        let cut = json!({"serverContent": {
            "interrupted": true,
            "modelTurn": {"parts": [{"text": "click the "}, {"inlineData": {"data": "YWI="}}]},
            "outputTranscription": {"text": "Send button"},
        }});
        assert_eq!(
            events(&mut gemini(), [cut]),
            [Event::Interrupted, Event::Voice(b"ab".into())]
        );
    }

    #[test]
    fn an_error_says_what_is_wrong_and_no_key() {
        let key = format!("AIza{}", "x".repeat(35));
        let error = json!({"error": {"status": "RESOURCE_EXHAUSTED", "message": format!("quota for {key}")}});
        assert_eq!(
            events(&mut gemini(), [error]),
            [Event::Problem("quota for [redacted] (RESOURCE_EXHAUSTED)".into())]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn goes_on_with_the_same_conversation_for_two_hours() {
        let mut gemini = gemini();
        assert!(!gemini.goes_on());
        let messages = [
            json!({"setupComplete": {}}),
            json!({"sessionResumptionUpdate": {"newHandle": "h1", "resumable": true}}),
            // Not now, but the last one is still good.
            json!({"sessionResumptionUpdate": {"resumable": false}}),
            json!({"goAway": {"timeLeft": "10s"}}),
            json!({"unknown": 1}),
        ];
        assert_eq!(read(&mut gemini, messages), [Signal::Ready, Signal::Leaving]);
        assert!(gemini.goes_on());
        assert_eq!(gemini.hello()["setup"]["sessionResumption"], json!({"handle": "h1"}));
        advance(Duration::from_secs(2 * 60 * 60)).await;
        assert!(!gemini.goes_on());
        assert_eq!(gemini.hello()["setup"]["sessionResumption"], json!({}));
    }
}
