//! `gemini-computer-use:` plans with a Gemini model trained to use a
//! computer. It calls actions instead of writing lines, so each one is
//! written as command lines as soon as it arrives.

mod actions;

use async_stream::try_stream;
use freefall_http::Http;
use freefall_kernel::{Delta, Model, ModelError, Turn};
use futures_util::stream::LocalBoxStream;
use serde_json::json;

use crate::gemini::{Piece, Service};

/// The screen it is told about without a screenshot.
const SCREEN: (u32, u32) = (1280, 800);

pub struct ComputerUse(Service);

impl ComputerUse {
    pub fn new(http: &Http, model: &str, key: Option<&str>, base_url: &str) -> ComputerUse {
        ComputerUse(Service::new(http, "gemini-computer-use", model, key, base_url))
    }
}

impl Model for ComputerUse {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<Delta, ModelError>> {
        let screen = turn.images.last().map_or(SCREEN, |f| (f.width, f.height));
        let tools = json!([{"computerUse": {"environment": "ENVIRONMENT_DESKTOP"}}]);
        Box::pin(try_stream! {
            // What it writes is talk, not lines: it is said, a line at a time.
            let mut talk = String::new();
            for await piece in self.0.reply(turn, None, Some(tools)) {
                let action = match piece? {
                    Piece::Text(text) => {
                        talk += &text;
                        if !text.contains('\n') {
                            continue;
                        }
                        vec![]
                    }
                    Piece::Call { name, args } => actions::lines(&name, &args, screen),
                };
                for line in said(&mut talk).into_iter().chain(action) {
                    turn.timing.mark_token();
                    yield (line + "\n").into();
                }
            }
            if let Some(line) = said(&mut talk) {
                turn.timing.mark_token();
                yield (line + "\n").into();
            }
        })
    }
}

fn said(talk: &mut String) -> Option<String> {
    let talk = std::mem::take(talk);
    (!talk.trim().is_empty()).then(|| actions::say(&talk))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{events, frame, reply_to, sent, text_of};
    use freefall_http::testing::{Answer, StubServer};
    use freefall_kernel::StreamTiming;
    use serde_json::Value;

    fn at(server: &StubServer) -> ComputerUse {
        ComputerUse::new(&Http::new(), "models/gemini-4-neon", Some("g"), &server.url("/v1beta"))
    }

    fn parts(parts: Value) -> Value {
        json!({"candidates": [{"content": {"parts": parts}}]})
    }

    fn call(name: &str, args: Value) -> Value {
        json!({"functionCall": {"name": name, "args": args}})
    }

    #[tokio::test]
    async fn each_action_is_written_as_lines_for_the_screenshot() {
        let server = StubServer::start([events(&[
            parts(json!([{"text": "Internal reasoning", "thought": true}, call("click", json!({"x": 500, "y": 250}))])),
            parts(json!([
                {"text": "Now I "},
                {"text": "type"},
                call("type", json!({"text": "Freefall", "press_enter": true})),
                call("teleport_cursor", json!({})),
            ])),
            parts(json!([{"text": " \n"}, {"text": "All\ndone"}, {"text": "bye"}])),
            json!({"usageMetadata": {"promptTokenCount": 1200, "candidatesTokenCount": 45}}),
        ])]);
        let (model, timing) = (at(&server), StreamTiming::start());
        assert_eq!(model.name(), "gemini-computer-use:gemini-4-neon");
        let pieces = reply_to(&model, "go", &[frame(1440, 900)], &timing).await.unwrap();
        let lines: Vec<&str> = pieces.iter().map(|d| d.text.trim_end()).collect();
        assert_eq!(
            lines,
            [
                "click 720 225",
                r#"say "Now I type""#,
                r#"type "Freefall""#,
                "press return",
                r#"say "Unsupported Gemini action teleport_cursor""#,
                r#"say "All done""#,
                r#"say "bye""#,
            ]
        );
        assert_eq!(
            (timing.input_tokens.get(), timing.output_tokens.get()),
            (Some(1200), Some(45))
        );
        assert!(timing.first_token().is_some() && timing.done().is_some());
        let request = &server.requests()[0];
        assert_eq!(
            request.path,
            "/v1beta/models/gemini-4-neon:streamGenerateContent?alt=sse"
        );
        let body = request.json();
        assert_eq!(
            body["tools"],
            json!([{"computerUse": {"environment": "ENVIRONMENT_DESKTOP"}}])
        );
        assert_eq!(body["contents"][0]["parts"][0]["inlineData"]["mimeType"], "image/jpeg");
        let generation = json!({"maxOutputTokens": 2848, "thinkingConfig": {"thinkingLevel": "low"}});
        assert_eq!(body["generationConfig"], generation);
    }

    #[tokio::test]
    async fn an_action_shows_that_it_works_without_the_thinking_setting() {
        let click = || events(&[parts(json!([call("click", json!({"x": 500, "y": 500}))]))]);
        let server = StubServer::start([Answer::status(400, "{}"), click(), click()]);
        let model = at(&server);
        for _ in 0..2 {
            assert_eq!(text_of(&model, &[]).await, "click 640 400\n");
        }
        let sent = sent(&server);
        assert!(sent[0] != sent[1] && sent[1] == sent[2]);
    }
}
