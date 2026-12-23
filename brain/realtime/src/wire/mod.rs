//! What each service writes and reads. No other module knows its messages.

mod gemini;
mod interactions;
mod openai;
mod qwen;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use freefall_http::error_text;
use freefall_protocol::media::RATE;
use freefall_speech::resampled;
use serde_json::{Value, json};
use url::Url;

pub use gemini::Gemini;
pub use interactions::Interactions;
pub use openai::OpenAi;
pub use qwen::Qwen;

use crate::service::{Event, Facts, Input};

/// 100 ms of it at [`RATE`].
pub const SILENCE: [i16; 2400] = [0; 2400];

/// One way to talk to a service. It only turns the conversation into messages
/// and back; what carries them is somebody else's business.
pub trait Wire {
    fn facts(&self) -> Facts;

    /// What a new connection begins with. When there was one before, it goes
    /// on with that conversation.
    fn hello(&mut self) -> Value;

    /// Nothing for what the service has no use for.
    fn write(&mut self, input: &Input) -> Vec<Value>;

    fn read(&mut self, message: &Value) -> Vec<Signal>;

    /// Whether a new connection can go on where this one ends.
    fn goes_on(&self) -> bool {
        false
    }

    /// What to say when the conversation is over.
    fn goodbye(&self) -> Option<Value> {
        None
    }
}

/// What a message of a service means.
#[derive(Debug, Clone, PartialEq)]
pub enum Signal {
    /// Something for the conversation.
    Event(Event),
    /// The service hears and sees from now on.
    Ready,
    /// This connection will end soon.
    Leaving,
    /// The conversation is over.
    Over,
    /// This has to be said to the service now.
    Say(Value),
}

impl From<Event> for Signal {
    fn from(event: Event) -> Signal {
        Signal::Event(event)
    }
}

/// A function the service may call.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

/// What a service is told before the conversation begins.
#[derive(Debug, Clone, Copy)]
pub struct Brief<'a> {
    pub model: &'a str,
    pub instructions: &'a str,
    pub tools: &'a [ToolSpec],
    /// The user has finished after this much silence.
    pub silence_ms: u32,
    /// Somebody listens to the model's voice.
    pub speak: bool,
}

/// The tools the way OpenAI takes them, and Google's Interactions API too.
fn functions(tools: &[ToolSpec]) -> Value {
    let function = |tool: &ToolSpec| {
        json!({
            "type": "function", "name": tool.name, "description": tool.description, "parameters": tool.parameters,
        })
    };
    tools.iter().map(function).collect()
}

/// The microphone's sound at the rate of a service, as text.
fn sound(samples: &[i16], rate: u32) -> String {
    let samples = resampled(samples, RATE, rate).map(|level| level as i16);
    STANDARD.encode(samples.flat_map(i16::to_le_bytes).collect::<Vec<u8>>())
}

/// A piece of the model's voice, when there is any in it.
fn voice(data: &Value) -> Option<Event> {
    let sound = STANDARD.decode(data.as_str()?).ok()?;
    (!sound.is_empty()).then_some(Event::Voice(sound))
}

/// More words, when there are any.
fn words(text: &Value) -> Option<String> {
    text.as_str().filter(|text| !text.is_empty()).map(str::to_owned)
}

fn call(id: &Value, tool: &Value, args: &Value) -> Event {
    let args = match args {
        Value::Null => json!({}),
        // A text that is not JSON goes on as it is: the model hears that its
        // call could not be read.
        Value::String(text) => serde_json::from_str(text).unwrap_or_else(|_| args.clone()),
        args => args.clone(),
    };
    Event::Call {
        id: words(id).unwrap_or_default(),
        tool: words(tool).unwrap_or_default(),
        args,
    }
}

/// What `{"error": ...}` says.
fn problem(message: &Value) -> Event {
    Event::Problem(error_text(message.to_string().as_bytes()))
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// The host in an address of the settings, with its scheme, and the version of
/// Google's API there.
fn google(base_url: &str) -> (String, String) {
    let url = Url::parse(base_url).expect("the settings check their addresses");
    let version = url
        .path_segments()
        .and_then(|mut parts| parts.find(|part| part.starts_with('v')))
        .unwrap_or("v1beta");
    (url.origin().ascii_serialization(), version.to_owned())
}

#[cfg(test)]
mod testing {
    use std::rc::Rc;

    use freefall_kernel::Frame;
    use tokio::sync::oneshot;

    use super::*;
    use crate::service::Shot;

    pub fn brief(model: &str) -> Brief<'_> {
        static TOOLS: std::sync::LazyLock<Vec<ToolSpec>> = std::sync::LazyLock::new(|| {
            vec![ToolSpec {
                name: "act".into(),
                description: "Do it".into(),
                parameters: json!({"type": "object"}),
            }]
        });
        Brief {
            model,
            instructions: "be brief",
            tools: &TOOLS,
            silence_ms: 300,
            speak: false,
        }
    }

    pub fn shot(part: Option<&str>) -> Input {
        Input::Screen(Shot {
            frame: Rc::new(Frame::new(b"\xff\xd8jpeg".to_vec(), 10, 10, 0.0)),
            part: part.map(str::to_owned),
            sent: oneshot::channel().0,
        })
    }

    pub fn result(id: &str, result: Value) -> Input {
        Input::Result {
            id: id.into(),
            tool: "act".into(),
            result,
        }
    }

    /// 40 ms of a loud sound at 24 kHz.
    pub fn loud() -> Input {
        Input::Sound([1000; 960].into())
    }

    /// What the service gets to hear.
    pub fn heard(data: &Value) -> Vec<i16> {
        let bytes = STANDARD.decode(data.as_str().unwrap()).unwrap();
        bytes.chunks(2).map(|x| i16::from_le_bytes([x[0], x[1]])).collect()
    }

    /// What `messages` mean, one after another.
    pub fn read(wire: &mut dyn Wire, messages: impl IntoIterator<Item = Value>) -> Vec<Signal> {
        messages.into_iter().flat_map(|message| wire.read(&message)).collect()
    }

    /// The same when all of it is for the conversation.
    pub fn events(wire: &mut dyn Wire, messages: impl IntoIterator<Item = Value>) -> Vec<Event> {
        let event = |signal| match signal {
            Signal::Event(event) => event,
            other => panic!("{other:?}"),
        };
        read(wire, messages).into_iter().map(event).collect()
    }

    pub fn said(words: &str) -> Event {
        Event::Said(words.into())
    }

    pub fn call(id: &str, tool: &str, args: Value) -> Event {
        Event::Call {
            id: id.into(),
            tool: tool.into(),
            args,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_service_sees_more_than_it_takes() {
        let brief = testing::brief("m");
        let gemini = Gemini::new(&brief).facts();
        let interactions = Interactions::new(&brief).facts();
        let openai = OpenAi::new(&brief).facts();
        let qwen = Qwen::new(&brief).facts();
        for (facts, steady, burst) in [
            (gemini, 1.0, 1.0),
            (interactions, 1.0, 1.0),
            (openai, 0.5, 2.5),
            (qwen, 1.0, 2.0),
        ] {
            assert_eq!((facts.fps, facts.burst_fps), (steady, burst));
        }
        // Only there does every screenshot cost something with every reply.
        assert_eq!(
            [gemini, interactions, openai, qwen].map(|facts| facts.kept),
            [None, None, Some(2), None]
        );
    }

    #[test]
    fn a_call_keeps_its_arguments_in_any_form() {
        for (args, read) in [
            (json!({"text": "hi"}), json!({"text": "hi"})),
            (json!("{\"text\": \"hi\"}"), json!({"text": "hi"})),
            (json!("{\"text\": \"h"), json!("{\"text\": \"h")),
            (Value::Null, json!({})),
        ] {
            assert_eq!(
                call(&json!("c1"), &json!("say"), &args),
                testing::call("c1", "say", read)
            );
        }
    }

    #[test]
    fn a_voice_without_sound_is_none() {
        assert_eq!(voice(&json!("YWI=")), Some(Event::Voice(b"ab".into())));
        for empty in [json!(""), json!("not base64!"), Value::Null] {
            assert_eq!(voice(&empty), None, "{empty}");
        }
    }

    #[test]
    fn finds_the_version_in_an_address_of_google() {
        for (base_url, host, version) in [
            (
                "https://generativelanguage.googleapis.com/v1beta",
                "https://generativelanguage.googleapis.com",
                "v1beta",
            ),
            ("https://gateway.example/google/v1", "https://gateway.example", "v1"),
            ("http://127.0.0.1:9000", "http://127.0.0.1:9000", "v1beta"),
        ] {
            assert_eq!(google(base_url), (host.into(), version.into()));
        }
    }
}
