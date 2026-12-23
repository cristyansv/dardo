//! OpenRouter: one key, most models.
//!
//! Reasoning is off, for speed. Some models refuse that ("Reasoning is
//! mandatory"): they are asked once more at the lowest effort all of them
//! take, and from then on.

use freefall_http::Http;
use freefall_kernel::model::Space;
use freefall_kernel::{Model, ModelError, Turn};
use futures_util::stream::LocalBoxStream;
use serde_json::json;

use crate::openai_compatible::OpenAiCompatible;
use crate::thinking::Unthinking;

pub struct OpenRouter {
    chat: OpenAiCompatible,
    unthinking: Unthinking,
}

impl OpenRouter {
    pub fn new(http: &Http, model: &str, key: Option<&str>, base_url: &str) -> OpenRouter {
        let without = "no OpenRouter API key (set OPENROUTER_API_KEY)";
        let chat = OpenAiCompatible::over(http, "openrouter", model, key, Some(without), base_url);
        OpenRouter {
            chat: chat.header("x-title", "Freefall"),
            unthinking: Unthinking::unless("reasoning is mandatory"),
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

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<String, ModelError>> {
        let request = move |reasons, max_tokens| {
            let reasoning = if reasons {
                json!({"effort": "low", "exclude": true})
            } else {
                json!({"enabled": false})
            };
            let extra = json!({"reasoning": reasoning, "usage": {"include": true}});
            self.chat.ask(turn, max_tokens, extra)
        };
        Box::pin(self.unthinking.ask(turn.max_tokens, request))
    }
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
