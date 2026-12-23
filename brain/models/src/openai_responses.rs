//! OpenAI's Responses API.

use std::rc::Rc;

use async_stream::try_stream;
use freefall_http::image::DataUrl;
use freefall_http::{Http, error_text};
use freefall_kernel::{Frame, Model, ModelError, Role, Turn};
use freefall_text::text::prefix;
use futures_util::stream::LocalBoxStream;
use serde::Serialize;
use serde_json::Value;

use crate::endpoint::{Endpoint, bearer, count};
use crate::prompt::with_images;

const MAX_ERROR: usize = 200;

pub struct OpenAiResponses {
    model: String,
    endpoint: Endpoint,
}

impl OpenAiResponses {
    pub fn new(http: &Http, model: &str, key: Option<&str>, base_url: &str) -> OpenAiResponses {
        let endpoint = Endpoint::new(http, format!("openai:{model}"), format!("{base_url}/responses"));
        let without = "no OpenAI API key (set OPENAI_API_KEY)";
        let endpoint = endpoint.key("authorization", key.map(bearer), Some(without));
        OpenAiResponses {
            model: model.into(),
            endpoint,
        }
    }
}

impl Model for OpenAiResponses {
    fn name(&self) -> &str {
        self.endpoint.name()
    }

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<String, ModelError>> {
        Box::pin(try_stream! {
            let body = Body {
                model: &self.model,
                input: with_images(turn.messages, turn.images, Item::new),
                stream: true,
                store: false,
                max_output_tokens: turn.max_tokens,
            };
            for await event in self.endpoint.events(&body, turn.timing) {
                let event = event?;
                match event["type"].as_str().unwrap_or_default() {
                    "response.output_text.delta" => {
                        turn.timing.mark_token();
                        yield event["delta"].as_str().unwrap_or_default().into();
                    }
                    "response.completed" => {
                        let (usage, timing) = (&event["response"]["usage"], turn.timing);
                        count(&timing.input_tokens, usage, &["input_tokens"]);
                        count(&timing.cached_tokens, &usage["input_tokens_details"], &["cached_tokens"]);
                        count(&timing.output_tokens, usage, &["output_tokens"]);
                        timing.mark_done();
                        return;
                    }
                    kind @ ("error" | "response.failed" | "response.incomplete" | "response.refusal.done") => {
                        Err(ModelError::other(format!("OpenAI Responses: {kind}{}", reason(&event))))?;
                    }
                    _ => {}
                }
            }
            Err(ModelError::other("Responses stream ended prematurely"))?;
        })
    }
}

fn reason(event: &Value) -> String {
    let response = &event["response"];
    // An `error` event is the error itself.
    let own = event["message"].is_string().then_some(event);
    [&event["error"], &response["error"], &response["incomplete_details"]]
        .into_iter()
        .chain(own)
        .find(|e| e.is_object())
        .map(|e| format!(": {}", prefix(&error_text(e.to_string().as_bytes()), MAX_ERROR)))
        .unwrap_or_default()
}

#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    input: Vec<Item<'a>>,
    stream: bool,
    /// OpenAI keeps nothing of it.
    store: bool,
    max_output_tokens: u32,
}

#[derive(Serialize)]
struct Item<'a> {
    role: &'static str,
    content: Content<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Content<'a> {
    Text(&'a str),
    Parts(Vec<Part<'a>>),
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Part<'a> {
    InputText { text: &'a str },
    InputImage { image_url: DataUrl<'a> },
}

impl<'a> Item<'a> {
    fn new(role: Role, text: &'a str, images: &'a [Rc<Frame>]) -> Item<'a> {
        let content = if images.is_empty() {
            Content::Text(text)
        } else {
            let text = (!text.is_empty()).then_some(Part::InputText { text });
            let images = images.iter().map(|f| Part::InputImage { image_url: DataUrl(f) });
            Content::Parts(text.into_iter().chain(images).collect())
        };
        Item {
            role: role.as_str(),
            content,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{counted, events, frame, reply_to, sent};
    use freefall_http::testing::{Answer, StubServer};
    use freefall_kernel::StreamTiming;
    use serde_json::json;

    fn at(server: &StubServer) -> OpenAiResponses {
        OpenAiResponses::new(&Http::new(), "gpt-6-luna", Some("k"), &server.url("/v1"))
    }

    async fn error(answer: Answer) -> String {
        let server = StubServer::start([answer]);
        let timing = StreamTiming::start();
        let e = reply_to(&at(&server), "go", &[], &timing).await.unwrap_err();
        assert_eq!(timing.done(), None);
        e.to_string()
    }

    #[tokio::test]
    async fn streams_a_reply_to_a_screenshot() {
        let usage = json!({"input_tokens": 7, "input_tokens_details": {"cached_tokens": 5}, "output_tokens": 2});
        let server = StubServer::start([events(&[
            json!({"type": "response.created"}),
            json!({"type": "response.output_text.delta", "delta": "click 1 "}),
            json!({"type": "response.output_text.delta", "delta": "2\n"}),
            json!({"type": "response.completed", "response": {"usage": usage}}),
        ])]);
        let (model, timing) = (at(&server), StreamTiming::start());
        assert_eq!(model.name(), "openai:gpt-6-luna");
        let pieces = reply_to(&model, "go", &[frame(4, 2)], &timing).await.unwrap();
        assert_eq!(pieces, ["click 1 ", "2\n"]);
        assert_eq!(counted(&timing), (Some(7), Some(5), Some(2)));
        assert!(timing.first_token().is_some() && timing.done().is_some());
        let request = &server.requests()[0];
        assert_eq!(
            (request.path.as_str(), request.header("authorization")),
            ("/v1/responses", Some("Bearer k"))
        );
        let image = json!({"type": "input_image", "image_url": "data:image/jpeg;base64,/9hqcGVn"});
        assert_eq!(
            request.json(),
            json!({
                "model": "gpt-6-luna",
                "input": [
                    {"role": "system", "content": "SYS"},
                    {"role": "user", "content": [{"type": "input_text", "text": "go"}, image]},
                ],
                "stream": true,
                "store": false,
                "max_output_tokens": 800,
            })
        );
    }

    #[tokio::test]
    async fn a_failed_reply_keeps_its_reason() {
        let failed = json!({"error": {"code": "server_error", "message": "overloaded"}});
        for (event, shown) in [
            (
                json!({"type": "response.failed", "response": failed}),
                "OpenAI Responses: response.failed: overloaded (server_error)",
            ),
            (
                json!({"type": "error", "error": {"message": "bad"}}),
                "OpenAI Responses: error: bad",
            ),
            (
                json!({"type": "error", "code": "ERR_SOMETHING", "message": "went wrong", "param": null}),
                "OpenAI Responses: error: went wrong (ERR_SOMETHING)",
            ),
            (
                json!({"type": "response.incomplete", "response": {"incomplete_details": {"reason": "max_output_tokens"}}}),
                r#"OpenAI Responses: response.incomplete: {"reason":"max_output_tokens"}"#,
            ),
            (
                json!({"type": "response.refusal.done"}),
                "OpenAI Responses: response.refusal.done",
            ),
            (
                json!({"type": "response.output_text.delta", "delta": "half"}),
                "Responses stream ended prematurely",
            ),
        ] {
            assert_eq!(error(events(&[event])).await, shown);
        }
    }

    #[tokio::test]
    async fn an_http_error_keeps_the_reason_and_hides_the_key() {
        let key = format!("sk-{}", "a1B2".repeat(6));
        for (code, message, id, shown) in [
            (
                401,
                format!("Incorrect API key provided: {key}"),
                "invalid_api_key",
                "HTTP 401 from 127.0.0.1: Incorrect API key provided: [redacted] (invalid_api_key)",
            ),
            (
                429,
                "Rate limit reached for requests".into(),
                "rate_limit_exceeded",
                "HTTP 429 from 127.0.0.1: Rate limit reached for requests (rate_limit_exceeded)",
            ),
        ] {
            let body = json!({"error": {"message": message, "code": id}}).to_string();
            assert_eq!(error(Answer::status(code, body)).await, shown);
        }
        let page = Answer::ok("<html>login</html>").header("content-type", "text/html");
        assert_eq!(
            error(page).await,
            "127.0.0.1 sent no stream events (reply type text/html)"
        );
    }

    #[tokio::test]
    async fn without_a_key_it_is_not_asked() {
        let server = StubServer::start([Answer::ok("")]);
        let model = OpenAiResponses::new(&Http::new(), "m", None, &server.url(""));
        let e = reply_to(&model, "go", &[], &StreamTiming::start()).await.unwrap_err();
        assert_eq!(e.to_string(), "no OpenAI API key (set OPENAI_API_KEY)");
        assert!(sent(&server).is_empty());
    }
}
