//! Google Gemini over `streamGenerateContent`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::LazyLock;

use async_stream::try_stream;
use freefall_http::Http;
use freefall_http::image::{Base64, MIME};
use freefall_kernel::model::{Cause, Space};
use freefall_kernel::redact::redact_provider_text;
use freefall_kernel::{Delta, Frame, Model, ModelError, Role, StreamTiming, Turn};
use freefall_text::text::prefix;
use futures_util::Stream;
use futures_util::stream::LocalBoxStream;
use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::endpoint::{Endpoint, count};
use crate::prompt::{said, system, with_images};

/// Room for thinking on top of the turn's own tokens. Gemini counts thinking
/// against the limit: at level "low" one planner turn spent 53 to 183 tokens
/// on it, and with less than that it returned no text. Unused room costs
/// nothing.
const THINKING_ROOM: u32 = 2048;
/// The lowest output limit among the current models.
const MAX_OUTPUT: u32 = 32768;
const MAX_ERROR: usize = 200;

/// A Gemini model, for the planner (`Gemini`) and for computer use.
pub struct Service {
    endpoint: Endpoint,
    /// `None`: the model's own default.
    thinking: Cell<Option<Thinking>>,
}

/// A piece of a reply.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Text(String),
    Call { name: String, args: Value },
}

impl Service {
    /// `vendor`: how the settings name this way of asking.
    pub fn new(http: &Http, vendor: &str, model: &str, key: Option<&str>, base_url: &str) -> Service {
        let model = model.trim_start_matches("models/");
        let url = format!("{base_url}/models/{model}:streamGenerateContent?alt=sse");
        let without = "no Gemini API key (set GEMINI_API_KEY)";
        Service {
            endpoint: Endpoint::new(http, format!("{vendor}:{model}"), url).key(
                "x-goog-api-key",
                key.map(str::to_owned),
                Some(without),
            ),
            thinking: Cell::new(least_thinking(model)),
        }
    }

    pub fn name(&self) -> &str {
        self.endpoint.name()
    }

    /// A model that refuses the thinking setting (HTTP 400, before any
    /// output) is asked once more without it, and from then on if that worked.
    pub fn reply<'a>(
        &'a self,
        turn: Turn<'a>,
        temperature: Option<f64>,
        tools: Option<Value>,
    ) -> impl Stream<Item = Result<Piece, ModelError>> + 'a {
        try_stream! {
            let system = system(turn.messages);
            let mut body = Body {
                contents: with_images(said(turn.messages), turn.images, Content::new),
                generation_config: Generation::new(turn.max_tokens, temperature, self.thinking.get()),
                system_instruction: (!system.is_empty()).then_some(Content { role: None, parts: vec![Part::Text(&system)] }),
                tools,
            };
            let mut refused = false;
            loop {
                let asked = body.generation_config.thinking_config.is_some();
                for await event in self.endpoint.events(&body, turn.timing) {
                    let event = match event {
                        Err(e) if asked && matches!(e.cause, Cause::Status { code: 400, .. }) => {
                            refused = true;
                            break;
                        }
                        event => event?,
                    };
                    for piece in read(&event, turn.timing)? {
                        if refused && !matches!(&piece, Piece::Text(text) if text.trim().is_empty()) {
                            self.thinking.set(None);
                        }
                        yield piece;
                    }
                }
                if !(asked && refused) {
                    break;
                }
                body.generation_config = Generation::new(turn.max_tokens, temperature, None);
            }
            turn.timing.mark_done();
        }
    }
}

fn read<'e>(event: &'e Value, timing: &StreamTiming) -> Result<Vec<Piece>, ModelError> {
    if !event["error"].is_null() {
        let status = event["error"]["status"].as_str().unwrap_or("unknown");
        let detail = redact_provider_text(event["error"]["message"].as_str().unwrap_or_default());
        let detail = if detail.is_empty() {
            detail
        } else {
            format!(": {}", prefix(&detail, MAX_ERROR))
        };
        return Err(ModelError::other(format!("Gemini error: {status}{detail}")));
    }
    let list = |value: &'e Value| value.as_array().into_iter().flatten();
    let mut pieces = vec![];
    for candidate in list(&event["candidates"]) {
        for part in list(&candidate["content"]["parts"]) {
            if part["thought"] == true {
                continue;
            }
            if let Some(name) = part["functionCall"]["name"].as_str() {
                pieces.push(Piece::Call {
                    name: name.into(),
                    args: part["functionCall"]["args"].clone(),
                });
            } else if let Some(text) = part["text"].as_str().filter(|t| !t.is_empty()) {
                pieces.push(Piece::Text(text.into()));
            }
        }
        if candidate["finishReason"] == "MAX_TOKENS" {
            timing.truncated.set(true);
        }
    }
    let usage = &event["usageMetadata"];
    count(&timing.input_tokens, usage, &["promptTokenCount"]);
    count(&timing.cached_tokens, usage, &["cachedContentTokenCount"]);
    let written = ["candidatesTokenCount", "thoughtsTokenCount"];
    count(&timing.output_tokens, usage, &written);
    Ok(pieces)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Thinking {
    ThinkingBudget(u32),
    ThinkingLevel(&'static str),
}

const NONE: Thinking = Thinking::ThinkingBudget(0);
const MINIMAL: Thinking = Thinking::ThinkingLevel("minimal");
const LOW: Thinking = Thinking::ThinkingLevel("low");

/// The least each model accepts: a command line should not wait for thinking.
fn least_thinking(model: &str) -> Option<Thinking> {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"gemini-(\d+)(?:\.(\d+))?").expect("a constant"));
    let version = VERSION.captures(model);
    let number = |i| {
        version
            .as_ref()
            .and_then(|v| v.get(i))
            .and_then(|n| n.as_str().parse::<u32>().ok())
    };
    match (number(1).unwrap_or(2), number(2).unwrap_or(0)) {
        (4.., _)
            if ["live", "image", "tts", "embedding", "decision"]
                .iter()
                .any(|t| model.contains(t)) =>
        {
            None
        }
        (4.., _) => Some(LOW),
        _ if !model.contains("flash") => None,
        (..3, _) => Some(NONE),
        (3, 8..) => Some(LOW),
        _ => Some(MINIMAL),
    }
}

/// The limit for `max_tokens` of text from a model that may think.
fn output_limit(max_tokens: u32, thinking: Option<Thinking>) -> u32 {
    if matches!(thinking, Some(NONE | MINIMAL)) {
        return max_tokens;
    }
    max_tokens.max((max_tokens + THINKING_ROOM).min(MAX_OUTPUT))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Body<'a> {
    contents: Vec<Content<'a>>,
    generation_config: Generation,
    #[serde(skip_serializing_if = "Option::is_none")]
    system_instruction: Option<Content<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Generation {
    max_output_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking_config: Option<Thinking>,
}

impl Generation {
    fn new(max_tokens: u32, temperature: Option<f64>, thinking: Option<Thinking>) -> Generation {
        Generation {
            max_output_tokens: output_limit(max_tokens, thinking),
            temperature,
            thinking_config: thinking,
        }
    }
}

#[derive(Serialize)]
struct Content<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'static str>,
    parts: Vec<Part<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Part<'a> {
    #[serde(rename_all = "camelCase")]
    InlineData {
        mime_type: &'static str,
        data: Base64<'a>,
    },
    Text(&'a str),
}

impl<'a> Content<'a> {
    fn new(role: Role, text: &'a str, images: &'a [Rc<Frame>]) -> Content<'a> {
        let images = images.iter().map(|f| Part::InlineData {
            mime_type: MIME,
            data: Base64(f),
        });
        Content {
            role: Some(if role == Role::Assistant { "model" } else { "user" }),
            parts: images.chain((!text.is_empty()).then_some(Part::Text(text))).collect(),
        }
    }
}

/// Plans with a Gemini model.
pub struct Gemini(Service);

impl Gemini {
    pub fn new(http: &Http, model: &str, key: Option<&str>, base_url: &str) -> Gemini {
        Gemini(Service::new(http, "gemini", model, key, base_url))
    }
}

impl Model for Gemini {
    fn name(&self) -> &str {
        self.0.name()
    }

    /// Gemini points on the grid whatever the prompt asks for.
    fn space(&self) -> Space {
        Space::Norm1000
    }

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<Delta, ModelError>> {
        Box::pin(try_stream! {
            for await piece in self.0.reply(turn, Some(0.2), None) {
                if let Piece::Text(text) = piece? {
                    turn.timing.mark_token();
                    yield text.into();
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{counted, events, frame, reply_to, sent, text_of};
    use freefall_http::testing::{Answer, StubServer};
    use serde_json::json;

    fn at(server: &StubServer, model: &str) -> Gemini {
        Gemini::new(&Http::new(), model, Some("g"), &server.url("/v1beta"))
    }

    fn text(texts: &[&str]) -> Value {
        let parts: Vec<Value> = texts.iter().map(|t| json!({"text": t})).collect();
        json!({"candidates": [{"content": {"parts": parts}}]})
    }

    fn refusal() -> Answer {
        Answer::status(
            400,
            r#"{"error": {"message": "Request contains an invalid argument."}}"#,
        )
    }

    #[tokio::test]
    async fn streams_a_reply_to_a_screenshot() {
        let usage = json!({"promptTokenCount": 9, "cachedContentTokenCount": 8, "candidatesTokenCount": 3,
                           "thoughtsTokenCount": 2});
        let server = StubServer::start([events(&[
            json!({"candidates": [{"content": {"parts": [{"text": "thinking", "thought": true}, {"text": "press return\n"}]}}]}),
            json!({"candidates": [{"finishReason": "MAX_TOKENS"}],
                   "usageMetadata": usage}),
        ])]);
        let (model, timing) = (at(&server, "models/gemini-3.1-flash-lite"), StreamTiming::start());
        assert_eq!(
            (model.name(), model.space()),
            ("gemini:gemini-3.1-flash-lite", Space::Norm1000)
        );
        let pieces = reply_to(&model, "go", &[frame(4, 2)], &timing).await.unwrap();
        assert_eq!(pieces, ["press return\n".into()]);
        assert_eq!(counted(&timing), (Some(9), Some(8), Some(5)));
        assert!(timing.truncated.get() && timing.done().is_some());
        let request = &server.requests()[0];
        assert_eq!(
            request.path,
            "/v1beta/models/gemini-3.1-flash-lite:streamGenerateContent?alt=sse"
        );
        assert_eq!(request.header("x-goog-api-key"), Some("g"));
        let image = json!({"inlineData": {"mimeType": "image/jpeg", "data": "/9hqcGVn"}});
        assert_eq!(
            request.json(),
            json!({
                "contents": [{"role": "user", "parts": [image, {"text": "go"}]}],
                "systemInstruction": {"parts": [{"text": "SYS"}]},
                "generationConfig": {
                    "maxOutputTokens": 800,
                    "temperature": 0.2,
                    "thinkingConfig": {"thinkingLevel": "minimal"},
                },
            })
        );
    }

    #[test]
    fn its_own_messages_are_the_models() {
        let said = Content::new(Role::Assistant, "ok", &[]);
        assert_eq!(
            serde_json::to_value(said).unwrap(),
            json!({"role": "model", "parts": [{"text": "ok"}]})
        );
    }

    #[tokio::test]
    async fn a_model_that_refuses_the_thinking_setting_is_asked_without_it() {
        let server = StubServer::start([refusal(), events(&[text(&[" ", "ready"])]), events(&[text(&["ready"])])]);
        let model = at(&server, "gemini-4-neon");
        assert_eq!(text_of(&model, &[frame(4, 2)]).await, " ready");
        assert_eq!(text_of(&model, &[frame(4, 2)]).await, "ready");
        let mut sent = sent(&server);
        let refused = sent[0]["generationConfig"]
            .as_object_mut()
            .unwrap()
            .remove("thinkingConfig");
        assert_eq!(refused, Some(json!({"thinkingLevel": "low"})));
        assert!(sent.len() == 3 && sent[0] == sent[1] && sent[1] == sent[2]);
    }

    #[tokio::test]
    async fn the_setting_is_kept_until_a_reply_without_it_has_text() {
        for second in [refusal(), events(&[text(&[" ", "\t\n"])])] {
            let server = StubServer::start([refusal(), second, events(&[text(&["ready"])])]);
            let model = at(&server, "gemini-4-neon");
            let _ = reply_to(&model, "go", &[], &StreamTiming::start()).await;
            assert_eq!(sent(&server).len(), 2);
            assert_eq!(text_of(&model, &[]).await, "ready");
            let sent = sent(&server);
            assert!(sent[0] == sent[2] && sent[0] != sent[1]);
        }
    }

    #[tokio::test]
    async fn any_other_error_is_shown_and_not_asked_again() {
        let body = r#"{"error": {"message": "HTTP 400 from an earlier request"}}"#;
        let in_reply = json!({"error": {"status": "HTTP 400 from ", "message": "an earlier request"}});
        for (answer, shown) in [
            (
                Answer::status(429, body),
                "HTTP 429 from 127.0.0.1: HTTP 400 from an earlier request",
            ),
            (
                Answer::status(502, body),
                "HTTP 502 from 127.0.0.1: HTTP 400 from an earlier request",
            ),
            (events(&[in_reply]), "Gemini error: HTTP 400 from : an earlier request"),
            (events(&[json!({"error": {}})]), "Gemini error: unknown"),
        ] {
            let server = StubServer::start([answer]);
            let e = reply_to(&at(&server, "gemini-4-neon"), "go", &[], &StreamTiming::start())
                .await
                .unwrap_err();
            assert_eq!(e.to_string(), shown);
            assert_eq!(sent(&server).len(), 1);
        }
    }

    #[tokio::test]
    async fn without_a_key_it_is_not_asked() {
        let server = StubServer::start([Answer::ok("")]);
        let model = Gemini::new(&Http::new(), "m", None, &server.url(""));
        let e = reply_to(&model, "go", &[], &StreamTiming::start()).await.unwrap_err();
        assert_eq!(e.to_string(), "no Gemini API key (set GEMINI_API_KEY)");
        assert!(sent(&server).is_empty());
    }

    #[test]
    fn each_model_thinks_as_little_as_it_can() {
        for (model, least) in [
            ("gemini-2.5-flash", Some(NONE)),
            ("gemini-flash-latest", Some(NONE)),
            ("gemini-3.1-flash-lite", Some(MINIMAL)),
            ("gemini-3.5-flash-lite", Some(MINIMAL)),
            ("gemini-3.8-flash", Some(LOW)),
            ("gemini-3-pro", None),
            ("gemini-robotics-er-2-preview", None),
            ("gemini-4-hydrogen", Some(LOW)),
            ("gemini-4-neon", Some(LOW)),
            ("gemini-4-live", None),
        ] {
            assert_eq!(least_thinking(model), least, "{model}");
        }
    }

    #[test]
    fn a_model_that_may_think_gets_room_for_it() {
        for (max_tokens, thinking, limit) in [
            (600, Some(NONE), 600),
            (600, Some(MINIMAL), 600),
            (600, Some(LOW), 2648),
            (600, None, 2648),
            (MAX_OUTPUT - 10, Some(LOW), MAX_OUTPUT),
            (MAX_OUTPUT + 100, None, MAX_OUTPUT + 100),
        ] {
            assert_eq!(output_limit(max_tokens, thinking), limit, "{max_tokens} {thinking:?}");
        }
    }
}
