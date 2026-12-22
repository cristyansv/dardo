//! OpenRouter: one key, most models.
//!
//! Reasoning is off, for speed. Some models refuse that ("Reasoning is
//! mandatory"): they are asked once more at the lowest effort all of them
//! take, and from then on.

use std::cell::Cell;

use async_stream::try_stream;
use freefall_http::Http;
use freefall_kernel::model::{Cause, Space};
use freefall_kernel::{Delta, Model, ModelError, Turn};
use futures_util::stream::LocalBoxStream;
use serde_json::json;

use crate::openai_compatible::OpenAiCompatible;

/// What a model may spend on reasoning on top of the turn's own tokens. It
/// counts against `max_tokens`: without it a short turn can spend everything
/// thinking and return no command. Billed only when used.
const REASONING_ROOM: u32 = 2048;

pub struct OpenRouter {
    chat: OpenAiCompatible,
    /// This model said that its reasoning cannot be turned off.
    must_reason: Cell<bool>,
}

impl OpenRouter {
    pub fn new(http: &Http, model: &str, key: Option<&str>, base_url: &str) -> OpenRouter {
        let without = "no OpenRouter API key (set OPENROUTER_API_KEY)";
        let chat = OpenAiCompatible::over(http, "openrouter", model, key, Some(without), base_url);
        OpenRouter {
            chat: chat.header("x-title", "Freefall"),
            must_reason: Cell::new(false),
        }
    }
}

impl Model for OpenRouter {
    fn name(&self) -> &str {
        self.chat.name()
    }

    fn space(&self) -> Space {
        self.chat.space()
    }

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<Delta, ModelError>> {
        Box::pin(try_stream! {
            let mut reasons = self.must_reason.get();
            if !reasons {
                let extra = json!({"reasoning": {"enabled": false}, "usage": {"include": true}});
                for await piece in self.chat.ask(turn, turn.max_tokens, extra) {
                    match piece {
                        // It comes before any text, so nothing is said twice.
                        Err(e) if is_reasoning_mandatory(&e) => reasons = true,
                        piece => yield piece?,
                    }
                }
                self.must_reason.set(reasons);
            }
            if reasons {
                let extra = json!({"reasoning": {"effort": "low", "exclude": true}, "usage": {"include": true}});
                for await piece in self.chat.ask(turn, turn.max_tokens + REASONING_ROOM, extra) {
                    yield piece?;
                }
            }
        })
    }
}

fn is_reasoning_mandatory(e: &ModelError) -> bool {
    matches!(e.cause, Cause::Status { code: 400, .. })
        && e.to_string().to_lowercase().contains("reasoning is mandatory")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{events, reply_to, sent, text_of};
    use freefall_http::testing::{Answer, StubServer};
    use freefall_kernel::StreamTiming;

    const MANDATORY: &str =
        r#"{"error": {"message": "Reasoning is mandatory for this endpoint and cannot be disabled.", "code": 400}}"#;

    fn model(server: &StubServer) -> OpenRouter {
        OpenRouter::new(
            &Http::new(),
            "google/gemini-3.8-flash",
            Some("o"),
            &server.url("/api/v1"),
        )
    }

    fn answer() -> Answer {
        events(&[json!({"choices": [{"delta": {"content": "click 1 2"}}]})])
    }

    #[tokio::test]
    async fn asks_without_reasoning() {
        let server = StubServer::start([answer()]);
        assert_eq!(text_of(&model(&server), &[]).await, "click 1 2");
        let request = &server.requests()[0];
        assert_eq!(
            (request.header("authorization"), request.header("x-title")),
            (Some("Bearer o"), Some("Freefall"))
        );
        let body = request.json();
        assert_eq!(
            (&body["reasoning"], &body["max_tokens"]),
            (&json!({"enabled": false}), &json!(800))
        );
        assert_eq!(body["usage"], json!({"include": true}));
        let e = reply_to(
            &OpenRouter::new(&Http::new(), "m", None, ""),
            "go",
            &[],
            &StreamTiming::start(),
        )
        .await;
        assert!(e.unwrap_err().to_string().contains("OPENROUTER_API_KEY"));
    }

    #[tokio::test]
    async fn a_model_that_must_reason_is_asked_again_with_room_for_it() {
        let server = StubServer::start([Answer::status(400, MANDATORY), answer(), answer()]);
        let model = model(&server);
        for _ in 0..2 {
            assert_eq!(text_of(&model, &[]).await, "click 1 2");
        }
        let asked: Vec<_> = sent(&server)
            .iter()
            .map(|b| (b["reasoning"].clone(), b["max_tokens"].clone()))
            .collect();
        let low = (json!({"effort": "low", "exclude": true}), json!(2848));
        assert_eq!(asked, [(json!({"enabled": false}), json!(800)), low.clone(), low]);
    }

    #[tokio::test]
    async fn any_other_refusal_ends_the_turn() {
        for answers in [
            vec![Answer::status(
                400,
                r#"{"error": {"message": "max_tokens is too large"}}"#,
            )],
            vec![Answer::status(500, MANDATORY)],
            vec![Answer::status(400, MANDATORY), Answer::status(400, MANDATORY)],
        ] {
            let (asked, server) = (answers.len(), StubServer::start(answers));
            assert!(
                reply_to(&model(&server), "go", &[], &StreamTiming::start())
                    .await
                    .is_err()
            );
            assert_eq!(sent(&server).len(), asked);
        }
    }
}
