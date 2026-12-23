//! Anthropic's Messages API. Claude Code writes the same events and takes the
//! same content.
//!
//! Thinking is off, for speed. The models that always think do it as little as
//! they can.

use std::rc::Rc;

use async_stream::try_stream;
use freefall_http::Http;
use freefall_http::image::{Base64, MIME};
use freefall_kernel::price::{Price, Read};
use freefall_kernel::{Frame, Model, ModelError, Role, StreamTiming, Turn};
use futures_util::Stream;
use futures_util::stream::LocalBoxStream;
use serde::Serialize;
use serde_json::{Value, json};

use crate::endpoint::{Endpoint, count};
use crate::prompt::{said, system, with_images};
use crate::thinking::Unthinking;

const API_VERSION: &str = "2026-10-21";

pub struct Anthropic {
    model: String,
    endpoint: Endpoint,
    unthinking: Unthinking,
}

impl Anthropic {
    pub fn new(http: &Http, model: &str, key: Option<&str>, base_url: &str) -> Anthropic {
        let without = "no Anthropic API key (set ANTHROPIC_API_KEY)";
        let endpoint = Endpoint::new(http, format!("anthropic:{model}"), format!("{base_url}/messages"))
            .header("anthropic-version", API_VERSION)
            .key("x-api-key", key.map(str::to_owned), Some(without));
        Anthropic {
            model: model.into(),
            endpoint,
            unthinking: Unthinking::unless("thinking"),
        }
    }

    fn ask<'a>(
        &'a self,
        turn: Turn<'a>,
        thinks: bool,
        max_tokens: u32,
    ) -> impl Stream<Item = Result<String, ModelError>> + 'a {
        try_stream! {
            let body = Body {
                model: &self.model,
                max_tokens,
                messages: with_images(said(turn.messages), turn.images, Content::new),
                stream: true,
                system: system(turn.messages),
                thinking: if thinks {
                    json!({"output_config": {"effort": "low"}})
                } else {
                    json!({"thinking": {"type": "disabled"}})
                },
            };
            for await event in self.endpoint.events(&body, turn.timing) {
                match read(&event?, turn.timing)? {
                    Said::Text(text) => {
                        turn.timing.mark_token();
                        yield text;
                    }
                    Said::End => {
                        turn.timing.mark_done();
                        return;
                    }
                    Said::Nothing => {}
                }
            }
            Err(ModelError::other("Anthropic stream ended before message_stop"))?;
        }
    }
}

impl Model for Anthropic {
    fn name(&self) -> &str {
        self.endpoint.name()
    }

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<String, ModelError>> {
        let request = move |thinks, max_tokens| self.ask(turn, thinks, max_tokens);
        Box::pin(self.unthinking.ask(turn.max_tokens, request))
    }
}

#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    max_tokens: u32,
    messages: Vec<Content<'a>>,
    stream: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    system: String,
    #[serde(flatten)]
    thinking: Value,
}

/// A message.
#[derive(Serialize)]
pub struct Content<'a> {
    pub role: &'static str,
    pub content: Vec<Part<'a>>,
}

impl<'a> Content<'a> {
    pub fn new(role: Role, text: &'a str, images: &'a [Rc<Frame>]) -> Content<'a> {
        let image = |frame| Part::Image {
            source: Source {
                r#type: "base64",
                media_type: MIME,
                data: Base64(frame),
            },
        };
        // The images come first, as Anthropic recommends. It refuses an empty text.
        let text = (!text.is_empty()).then_some(Part::Text { text });
        Content {
            role: role.as_str(),
            content: images.iter().map(|f| image(f)).chain(text).collect(),
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part<'a> {
    Image { source: Source<'a> },
    Text { text: &'a str },
}

#[derive(Serialize)]
pub struct Source<'a> {
    r#type: &'static str,
    media_type: &'static str,
    data: Base64<'a>,
}

/// What an event of a reply says.
#[derive(Debug, PartialEq)]
pub enum Said {
    Text(String),
    /// The message is complete.
    End,
    Nothing,
}

pub fn read(event: &Value, timing: &StreamTiming) -> Result<Said, ModelError> {
    match event["type"].as_str() {
        // It thought in between, and what it wrote before that ends its line.
        Some("content_block_start") if event["content_block"]["type"] == "text" && timing.first_token().is_some() => {
            return Ok(Said::Text("\n".into()));
        }
        Some("content_block_delta") => {
            let delta = &event["delta"];
            let text = match delta["type"].as_str() {
                Some("text_delta") => delta["text"].as_str(),
                // Thinking, or the arguments of a tool.
                Some(_) => Some(""),
                None => None,
            };
            let text = text.ok_or_else(|| ModelError::other("Anthropic sent an invalid content block delta"))?;
            return Ok(if text.is_empty() {
                Said::Nothing
            } else {
                Said::Text(text.into())
            });
        }
        Some("message_start") => {
            let usage = &event["message"]["usage"];
            let read = ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"];
            count(&timing.input_tokens, usage, &read);
            count(&timing.cached_tokens, usage, &["cache_read_input_tokens"]);
            // More than these only when nobody stops the reply.
            count(&timing.output_tokens, usage, &["output_tokens"]);
            timing.price.set(price(&event["message"]));
        }
        Some("message_delta") => {
            count(&timing.output_tokens, &event["usage"], &["output_tokens"]);
            if event["delta"]["stop_reason"] == "max_tokens" {
                timing.truncated.set(true);
            }
        }
        Some("message_stop") => return Ok(Said::End),
        Some("error") => {
            let kind = event["error"]["type"].as_str().unwrap_or("unknown");
            return Err(ModelError::other(format!("Anthropic error: {kind}")));
        }
        _ => {}
    }
    Ok(Said::Nothing)
}

/// Of the model that answers, whatever name it was asked by.
fn price(message: &Value) -> Option<Price> {
    let usage = &message["usage"];
    let tokens = |count: &Value| count.as_u64().unwrap_or_default();
    let hour = tokens(&usage["cache_creation"]["ephemeral_1h_input_tokens"]);
    let read = Read {
        new: tokens(&usage["input_tokens"]),
        // Where nobody tells them apart, it is for five minutes, as usual.
        five_minutes: tokens(&usage["cache_creation_input_tokens"]).saturating_sub(hour),
        hour,
        cached: tokens(&usage["cache_read_input_tokens"]),
    };
    Price::of(message["model"].as_str()?, read)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{counted, events, frame, reply_to, sent, text_of};
    use freefall_http::testing::{Answer, StubServer};
    use serde_json::json;

    fn text(text: Value) -> Value {
        json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": text}})
    }

    /// The reply to a server that sends these events, and what it measured.
    async fn reply(sent: &[Value]) -> (Result<String, String>, StreamTiming) {
        let (server, timing) = (StubServer::start([events(sent)]), StreamTiming::start());
        let model = Anthropic::new(&Http::new(), "m", Some("k"), &server.url(""));
        let pieces = reply_to(&model, "go", &[], &timing).await;
        (pieces.map(|p| p.concat()).map_err(|e| e.to_string()), timing)
    }

    #[tokio::test]
    async fn sends_the_screenshot_before_the_text() {
        let server = StubServer::start([events(&[text(json!("ok")), json!({"type": "message_stop"})])]);
        let model = Anthropic::new(&Http::new(), "claude-haiku-5-5", Some("k"), &server.url("/v1"));
        reply_to(&model, "go", &[frame(4, 2)], &StreamTiming::start())
            .await
            .unwrap();
        let request = &server.requests()[0];
        assert_eq!(request.path, "/v1/messages");
        assert_eq!(
            (request.header("x-api-key"), request.header("anthropic-version")),
            (Some("k"), Some("2026-10-21"))
        );
        let image =
            json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "/9hqcGVn"}});
        let messages = json!([{"role": "user", "content": [image, {"type": "text", "text": "go"}]}]);
        assert_eq!(
            request.json(),
            json!({
                "model": "claude-haiku-5-5",
                "max_tokens": 800,
                "messages": messages,
                "stream": true,
                "system": "SYS",
                "thinking": {"type": "disabled"},
            })
        );
    }

    #[tokio::test]
    async fn a_model_that_always_thinks_is_asked_again_with_room_for_it() {
        // As Anthropic documents them.
        for refusal in [
            r#""thinking.type.disabled" is not supported for this model. Use "thinking.type.adaptive" and to minimize thinking, set "output_config.effort" to "low"."#,
            r#"To turn thinking off on this model, send "thinking": {"type": "between_tools"} instead of {"type": "disabled"}."#,
        ] {
            let refusal = json!({"type": "error", "error": {"type": "invalid_request_error", "message": refusal}});
            let refusal = Answer::status(400, refusal.to_string());
            let answer = || events(&[text(json!("wait 1")), json!({"type": "message_stop"})]);
            let server = StubServer::start([refusal, answer(), answer()]);
            let model = Anthropic::new(&Http::new(), "claude-opus-5-6", Some("k"), &server.url("/v1"));
            for _ in 0..2 {
                assert_eq!(text_of(&model, &[]).await, "wait 1");
            }
            let asked = |body: &Value| ["thinking", "output_config", "max_tokens"].map(|field| body[field].clone());
            let without = [json!({"type": "disabled"}), json!(null), json!(800)];
            let with = [json!(null), json!({"effort": "low"}), json!(2848)];
            let bodies: Vec<_> = sent(&server).iter().map(asked).collect();
            assert_eq!(bodies, [without, with.clone(), with]);
        }
    }

    #[tokio::test]
    async fn any_other_refusal_ends_the_turn() {
        let refusal = r#"{"error": {"type": "invalid_request_error", "message": "max_tokens: too large"}}"#;
        let server = StubServer::start([Answer::status(400, refusal)]);
        let model = Anthropic::new(&Http::new(), "m", Some("k"), &server.url(""));
        let refused = reply_to(&model, "go", &[], &StreamTiming::start()).await;
        assert!(refused.unwrap_err().to_string().contains("too large"));
        assert_eq!(sent(&server).len(), 1);
    }

    #[tokio::test]
    async fn streams_the_text_and_counts_the_tokens() {
        let read = json!({"input_tokens": 12, "cache_creation_input_tokens": 400, "cache_read_input_tokens": 3000});
        let (reply, timing) = reply(&[
            json!({"type": "message_start", "message": {"usage": read}}),
            json!({"type": "content_block_delta", "delta": {"type": "thinking_delta", "thinking": "hm"}}),
            text(json!("click 1 ")),
            text(json!("2\n")),
            json!({"type": "message_delta", "delta": {"stop_reason": "max_tokens"}, "usage": {"output_tokens": 4}}),
            json!({"type": "message_stop"}),
        ])
        .await;
        assert_eq!(reply.unwrap(), "click 1 2\n");
        assert_eq!(counted(&timing), (Some(3412), Some(3000), Some(4)));
        assert!(timing.truncated.get() && timing.first_token().is_some() && timing.done().is_some());
    }

    #[tokio::test]
    async fn what_it_writes_after_a_thought_begins_a_line() {
        let begins = |kind: &str| json!({"type": "content_block_start", "content_block": {"type": kind}});
        let (reply, _) = reply(&[
            begins("thinking"),
            begins("text"),
            text(json!("click 1 ")),
            text(json!("2")),
            begins("thinking"),
            begins("text"),
            text(json!("press tab")),
            json!({"type": "message_stop"}),
        ])
        .await;
        assert_eq!(reply.unwrap(), "click 1 2\npress tab");
    }

    /// As Claude Code tells it, and what it says that the request would cost:
    /// 0.0024807 dollars.
    #[tokio::test]
    async fn a_reply_costs_what_the_model_that_gave_it_does() {
        let costs = async |model: Value, kept: Value| {
            let usage = json!({
                "input_tokens": 2, "cache_creation_input_tokens": 415, "cache_read_input_tokens": 4067,
                "cache_creation": kept, "output_tokens": 1,
            });
            let (_, timing) = reply(&[
                json!({"type": "message_start", "message": {"model": model, "usage": usage}}),
                json!({"type": "message_delta", "delta": {}, "usage": {"output_tokens": 41}}),
            ])
            .await;
            let tokens = timing.tokens();
            (tokens.microdollars, tokens.unpriced)
        };
        let sonnet = json!("claude-sonnet-5-6");
        let hour = json!({"ephemeral_5m_input_tokens": 0, "ephemeral_1h_input_tokens": 415});
        assert_eq!(costs(sonnet.clone(), hour.clone()).await, (2481, 0));
        let both = json!({"ephemeral_5m_input_tokens": 400, "ephemeral_1h_input_tokens": 15});
        assert_eq!(costs(sonnet.clone(), both).await, (1881, 0));
        // Where nobody tells them apart, it is for five minutes, as usual.
        assert_eq!(costs(sonnet, json!(null)).await, (1858, 0));
        for unknown in [json!("claude-next"), json!(null)] {
            assert_eq!(costs(unknown, hour.clone()).await, (0, 2 + 415 + 4067 + 41));
        }
    }

    /// It has read all the same.
    #[tokio::test]
    async fn a_reply_that_is_cut_off_has_its_tokens_counted() {
        let usage = json!({"input_tokens": 4, "cache_read_input_tokens": 3000, "output_tokens": 2});
        let begins = json!({"type": "message_start", "message": {"usage": usage}});
        let (reply, timing) = reply(&[begins, text(json!("half a line"))]).await;
        assert!(reply.is_err());
        assert_eq!(counted(&timing), (Some(3004), Some(3000), Some(2)));
    }

    #[tokio::test]
    async fn a_reply_that_makes_no_sense_or_is_cut_off_is_an_error() {
        let invalid = "Anthropic sent an invalid content block delta";
        for (event, shown) in [
            (text(json!("half a line")), "Anthropic stream ended before message_stop"),
            (text(json!(["not text"])), invalid),
            (json!({"type": "content_block_delta", "delta": null}), invalid),
            (
                json!({"type": "error", "error": {"type": "overloaded_error"}}),
                "Anthropic error: overloaded_error",
            ),
            (json!({"type": "error"}), "Anthropic error: unknown"),
        ] {
            let (reply, timing) = reply(&[event]).await;
            assert_eq!(reply.unwrap_err(), shown);
            assert_eq!(timing.done(), None);
        }
    }

    #[tokio::test]
    async fn without_a_key_it_is_not_asked() {
        let server = StubServer::start([Answer::ok("")]);
        let model = Anthropic::new(&Http::new(), "m", None, &server.url(""));
        let e = reply_to(&model, "go", &[], &StreamTiming::start()).await.unwrap_err();
        assert_eq!(e.to_string(), "no Anthropic API key (set ANTHROPIC_API_KEY)");
        assert!(sent(&server).is_empty());
    }
}
