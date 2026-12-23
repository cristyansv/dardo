//! Chat Completions, which most model servers speak: Ollama, LM Studio, vLLM
//! and the services that serve many labs' models.

use std::rc::Rc;
use std::sync::LazyLock;

use async_stream::try_stream;
use freefall_http::Http;
use freefall_http::image::DataUrl;
use freefall_kernel::config::is_loopback_url;
use freefall_kernel::model::Space;
use freefall_kernel::redact::redact_provider_text;
use freefall_kernel::{Frame, Model, ModelError, Role, Turn};
use freefall_text::text::prefix;
use futures_util::Stream;
use futures_util::stream::LocalBoxStream;
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value, json};
use url::Url;

use crate::endpoint::{Endpoint, bearer, count};
use crate::prompt::with_images;

const OLLAMA_PORT: u16 = 11434;
const MAX_ERROR: usize = 200;

pub struct OpenAiCompatible {
    vendor: String,
    model: String,
    endpoint: Endpoint,
    space: Space,
    /// What this server is asked on top of the common request.
    extra: Value,
}

impl OpenAiCompatible {
    /// A server that may work without a key, as one on this computer does.
    pub fn new(http: &Http, vendor: &str, model: &str, key: Option<&str>, base_url: &str) -> OpenAiCompatible {
        OpenAiCompatible::over(http, vendor, model, key, None, base_url)
    }

    /// `without`: what to tell the user when there is no key.
    pub(crate) fn over(
        http: &Http,
        vendor: &str,
        model: &str,
        key: Option<&str>,
        without: Option<&'static str>,
        base_url: &str,
    ) -> OpenAiCompatible {
        let endpoint = Endpoint::new(
            http,
            format!("{vendor}:{model}"),
            format!("{base_url}/chat/completions"),
        );
        OpenAiCompatible {
            vendor: vendor.into(),
            model: model.into(),
            endpoint: endpoint.key("authorization", key.map(bearer), without),
            space: space_of(model),
            extra: json!({}),
        }
    }

    /// Vercel AI Gateway: one key, models from many labs.
    pub fn vercel(http: &Http, model: &str, key: Option<&str>, base_url: &str) -> OpenAiCompatible {
        let without = "no Vercel AI Gateway key (set AI_GATEWAY_API_KEY)";
        OpenAiCompatible::over(http, "vercel", model, key, Some(without), base_url)
    }

    pub fn deepseek(http: &Http, model: &str, key: Option<&str>, base_url: &str) -> OpenAiCompatible {
        let without = "no DeepSeek API key (set DEEPSEEK_API_KEY)";
        OpenAiCompatible {
            // Asked for pixels it often misses vertically; on the grid it
            // lands on the target.
            space: Space::Norm1000,
            // On by default, at high effort. It would delay the first command
            // and can use up the reply before any command is written.
            extra: json!({"thinking": {"type": "disabled"}}),
            ..OpenAiCompatible::over(http, "deepseek", model, key, Some(without), base_url)
        }
    }

    /// Ollama thinks for seconds before the first command, so that is turned
    /// off unless the user keeps it on. Any other server is sent the effort
    /// from the settings, when there is one.
    pub fn thinking(mut self, base_url: &str, ollama_thinks: bool, effort: &str) -> OpenAiCompatible {
        let effort = effort.trim();
        self.extra = if is_ollama(&self.vendor, base_url) && !ollama_thinks {
            // One of them is read, depending on Ollama's version.
            json!({"reasoning_effort": "none", "think": false})
        } else if !effort.is_empty() {
            json!({"reasoning_effort": effort})
        } else {
            json!({})
        };
        self
    }

    pub(crate) fn header(mut self, name: &'static str, value: &str) -> OpenAiCompatible {
        self.endpoint = self.endpoint.header(name, value);
        self
    }

    /// One request; `extra` is an object with this server's own fields.
    pub(crate) fn ask<'a>(
        &'a self,
        turn: Turn<'a>,
        max_tokens: u32,
        extra: Value,
    ) -> impl Stream<Item = Result<String, ModelError>> + 'a {
        let timing = turn.timing;
        try_stream! {
            let body = Body {
                model: &self.model,
                messages: with_images(turn.messages, turn.images, ChatMessage::new),
                stream: true,
                max_tokens,
                temperature: 0.2,
                stream_options: Usage { include_usage: true },
                extra: extra.as_object().cloned().unwrap_or_default(),
            };
            for await event in self.endpoint.events(&body, timing) {
                let event = event?;
                if !event["error"].is_null() {
                    Err(self.refused(&event["error"]))?;
                }
                for choice in event["choices"].as_array().into_iter().flatten() {
                    if let Some(text) = choice["delta"]["content"].as_str().filter(|t| !t.is_empty()) {
                        timing.mark_token();
                        yield text.into();
                    }
                    if choice["finish_reason"] == "length" {
                        timing.truncated.set(true);
                    }
                }
                let usage = &event["usage"];
                count(&timing.input_tokens, usage, &["prompt_tokens"]);
                count(&timing.cached_tokens, &usage["prompt_tokens_details"], &["cached_tokens"]);
                count(&timing.output_tokens, usage, &["completion_tokens"]);
            }
            timing.mark_done();
        }
    }

    /// An error in the middle of the reply.
    fn refused(&self, error: &Value) -> ModelError {
        let message = match error {
            Value::String(text) => text,
            _ => error["message"].as_str().unwrap_or_default(),
        };
        let message = redact_provider_text(message);
        ModelError::other(format!("{} error: {}", self.vendor, prefix(&message, MAX_ERROR)))
    }
}

impl Model for OpenAiCompatible {
    fn name(&self) -> &str {
        self.endpoint.name()
    }

    fn space(&self) -> Space {
        self.space
    }

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<String, ModelError>> {
        Box::pin(self.ask(turn, turn.max_tokens, self.extra.clone()))
    }
}

#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    stream: bool,
    max_tokens: u32,
    temperature: f64,
    stream_options: Usage,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Serialize)]
struct Usage {
    include_usage: bool,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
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
    ImageUrl { image_url: ImageUrl<'a> },
    Text { text: &'a str },
}

#[derive(Serialize)]
struct ImageUrl<'a> {
    url: DataUrl<'a>,
}

impl<'a> ChatMessage<'a> {
    fn new(role: Role, text: &'a str, images: &'a [Rc<Frame>]) -> ChatMessage<'a> {
        let content = if images.is_empty() {
            Content::Text(text)
        } else {
            let images = images.iter().map(|f| Part::ImageUrl {
                image_url: ImageUrl { url: DataUrl(f) },
            });
            Content::Parts(
                images
                    .chain((!text.is_empty()).then_some(Part::Text { text }))
                    .collect(),
            )
        };
        ChatMessage {
            role: role.as_str(),
            content,
        }
    }
}

/// The `ollama:` name, or any other at Ollama's port on this computer.
fn is_ollama(vendor: &str, base_url: &str) -> bool {
    let port = || Url::parse(base_url).ok().and_then(|url| url.port());
    vendor == "ollama" || (is_loopback_url(base_url) && port() == Some(OLLAMA_PORT))
}

/// Models that point on the grid whoever serves them, as their makers say:
/// Gemini, Gemma 4, Qwen3-VL, Qwen3.5 to 3.8, and Holo3 and 4, which are made
/// from those. Qwen2.5-VL uses pixels.
fn space_of(model: &str) -> Space {
    static ON_GRID: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"gemini|(^|/)(qwen3-vl|qwen3\.[5-8]|gemma-?4|holo-?[34](\.\d+)?)($|[:-][^/]*$)")
            .expect("a constant")
    });
    if ON_GRID.is_match(&model.to_lowercase()) {
        Space::Norm1000
    } else {
        Space::Pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{counted, events, frame, reply_to, sent, text_of};
    use freefall_http::testing::{Answer, StubServer};
    use freefall_kernel::StreamTiming;

    fn at(server: &StubServer) -> OpenAiCompatible {
        OpenAiCompatible::new(&Http::new(), "lmstudio", "qwen", None, &server.url("/v1"))
    }

    fn text(text: &str) -> Value {
        json!({"choices": [{"delta": {"content": text}}]})
    }

    #[tokio::test]
    async fn streams_a_reply_to_a_screenshot() {
        let usage = json!({"prompt_tokens": 7, "prompt_tokens_details": {"cached_tokens": 5}, "completion_tokens": 2});
        let server = StubServer::start([events(&[
            json!({"choices": [{"delta": {"role": "assistant", "content": null, "reasoning_content": "hidden"}}]}),
            text("click 1 "),
            json!({"choices": [{"delta": {"content": "2\n"}, "finish_reason": "length"}], "usage": null, "error": null}),
            json!({"choices": [], "usage": usage}),
        ])]);
        let (model, timing) = (at(&server), StreamTiming::start());
        let pieces = reply_to(&model, "go", &[frame(4, 2)], &timing).await.unwrap();
        assert_eq!(pieces, ["click 1 ", "2\n"]);
        assert_eq!(counted(&timing), (Some(7), Some(5), Some(2)));
        assert!(timing.truncated.get() && timing.first_token().is_some() && timing.done().is_some());
        let request = &server.requests()[0];
        assert_eq!(
            (request.path.as_str(), request.header("authorization")),
            ("/v1/chat/completions", None)
        );
        let image = json!({"type": "image_url", "image_url": {"url": "data:image/jpeg;base64,/9hqcGVn"}});
        assert_eq!(
            request.json(),
            json!({
                "model": "qwen",
                "messages": [
                    {"role": "system", "content": "SYS"},
                    {"role": "user", "content": [image, {"type": "text", "text": "go"}]},
                ],
                "stream": true,
                "max_tokens": 800,
                "temperature": 0.2,
                "stream_options": {"include_usage": true},
            })
        );
    }

    #[tokio::test]
    async fn an_error_in_the_reply_is_shown_without_keys() {
        for (error, shown) in [
            (
                json!({"message": "XML syntax error on line 3"}),
                "lmstudio error: XML syntax error on line 3",
            ),
            (json!("plain words"), "lmstudio error: plain words"),
            // One of no known shape.
            (
                json!({"message": "bad key q8Zr2Lx9Wm4Tb7Vn3Kc6Yd1"}),
                "lmstudio error: bad key [redacted]",
            ),
            (
                json!("x ".repeat(200)),
                &format!("lmstudio error: {}", "x ".repeat(100)),
            ),
        ] {
            let server = StubServer::start([events(&[json!({"error": error})])]);
            let e = reply_to(&at(&server), "go", &[], &StreamTiming::start())
                .await
                .unwrap_err();
            assert_eq!(e.to_string(), shown);
        }
    }

    #[tokio::test]
    async fn a_model_the_server_does_not_have_names_the_setting() {
        let server = StubServer::start([Answer::status(
            404,
            r#"{"error": {"message": "model gone"}, "user_id": "u1"}"#,
        )]);
        let e = reply_to(&at(&server), "go", &[], &StreamTiming::start())
            .await
            .unwrap_err();
        let e = e.to_string();
        assert!(
            e.starts_with("HTTP 404 from 127.0.0.1: model gone Freefall asked this server for the model"),
            "{e}"
        );
        assert!(
            e.contains(r#""lmstudio:qwen""#) && e.contains(r#"provider = "lmstudio:<model name>""#),
            "{e}"
        );
        assert!(!e.contains("u1"), "{e}");
    }

    #[tokio::test]
    async fn each_service_gets_its_key_and_its_own_fields() {
        let http = Http::new();
        let server = StubServer::start(std::iter::repeat_n(events(&[text("ok")]), 7));
        let url = server.url("/v1");
        let compatible = |vendor| OpenAiCompatible::new(&http, vendor, "m", Some("k"), &url);
        let cases = [
            (
                OpenAiCompatible::deepseek(&http, "m", Some("k"), &url),
                json!({"thinking": {"type": "disabled"}}),
            ),
            (OpenAiCompatible::vercel(&http, "m", Some("k"), &url), json!({})),
            (
                compatible("ollama").thinking(&url, false, "high"),
                json!({"reasoning_effort": "none", "think": false}),
            ),
            (
                compatible("ollama").thinking(&url, true, "low"),
                json!({"reasoning_effort": "low"}),
            ),
            (compatible("ollama").thinking(&url, true, ""), json!({})),
            (
                compatible("vllm").thinking(&url, false, " none "),
                json!({"reasoning_effort": "none"}),
            ),
            (compatible("vllm").thinking(&url, false, ""), json!({})),
        ];
        for (i, (model, extra)) in cases.iter().enumerate() {
            assert_eq!(text_of(model, &[]).await, "ok");
            let request = &server.requests()[i];
            assert_eq!(request.header("authorization"), Some("Bearer k"));
            let mut body = request.json();
            let own = ["thinking", "reasoning_effort", "think"]
                .iter()
                .filter_map(|k| body.as_object_mut()?.remove_entry(*k));
            assert_eq!(Value::Object(own.collect()), *extra, "{}", model.name());
        }
    }

    #[tokio::test]
    async fn without_its_key_a_service_is_not_asked() {
        let (http, server) = (Http::new(), StubServer::start([Answer::ok("")]));
        for (model, name) in [
            (
                OpenAiCompatible::deepseek(&http, "m", None, &server.url("")),
                "DEEPSEEK_API_KEY",
            ),
            (
                OpenAiCompatible::vercel(&http, "m", None, &server.url("")),
                "AI_GATEWAY_API_KEY",
            ),
        ] {
            let e = reply_to(&model, "go", &[], &StreamTiming::start()).await.unwrap_err();
            assert!(e.to_string().contains(name), "{e}");
        }
        assert!(sent(&server).is_empty());
    }

    #[test]
    fn ollama_is_known_by_its_name_or_its_port_on_this_computer() {
        for (vendor, url, expected) in [
            ("ollama", "http://192.168.1.4:11434/v1", true),
            ("openai-compatible", "http://127.0.0.1:11434/v1", true),
            ("openai-compatible", "http://localhost:11434/v1", true),
            ("openai-compatible", "http://127.0.0.1:8000/v1", false),
            ("lmstudio", "http://localhost:1234/v1", false),
            ("openai-compatible", "https://example.com:11434/v1", false),
        ] {
            assert_eq!(is_ollama(vendor, url), expected, "{vendor} {url}");
        }
    }

    #[test]
    fn some_models_point_on_the_grid_whoever_serves_them() {
        let grid = "qwen3.5:4b qwen3.5:9b-q4_K_M Qwen/Qwen3.5-9B qwen3.5 qwen/qwen3-vl-8b qwen3.6:27b \
                    qwen/qwen3.7-plus Qwen/Qwen3.8-27B ahmadwaqar/holo-3.1:4b-q4 Hcompany/Holo3.1-4B holo3 \
                    Hcompany/Holo4-27B gemma4:e4b google/gemma-4-26b-a4b-it google/gemini-3.1-flash-lite";
        for model in grid.split_whitespace() {
            assert_eq!(space_of(model), Space::Norm1000, "{model}");
        }
        for model in "qwen2.5vl:7b qwen3:4b qwen3.50-fake qwen4 holo1.5:7b holonet gemma3:4b openai/gpt-5 qwen3.5/other"
            .split_whitespace()
        {
            assert_eq!(space_of(model), Space::Pixels, "{model}");
        }
    }
}
