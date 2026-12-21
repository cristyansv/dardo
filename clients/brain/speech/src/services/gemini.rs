//! Google Gemini, which is asked in words to write down a recording.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use freefall_http::{Http, Request};
use freefall_kernel::language;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Recognizer, SpeechError};
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};

use super::{Key, patience, wav};

const DEFAULT_MODEL: &str = "gemini-3.5-flash-lite";
const ASK: &str =
    "Transcribe this audio verbatim. Return only the spoken words, or an empty string if there is no speech.";

pub struct Gemini {
    http: Http,
    name: String,
    url: String,
    key: Key,
    prompt: String,
}

impl Gemini {
    /// `language` is a code such as `es`; empty: the model hears it.
    pub fn new(http: &Http, model: &str, language: &str, key: Key, base_url: &str) -> Gemini {
        let model = model.strip_prefix("models/").unwrap_or(model);
        let model = if model.is_empty() { DEFAULT_MODEL } else { model };
        let speaker = match language {
            "" => String::new(),
            code => format!("The speaker uses {}. ", language::name(code)),
        };
        Gemini {
            http: http.clone(),
            name: format!("gemini:{model}"),
            url: format!("{base_url}/models/{model}:generateContent"),
            key,
            prompt: speaker + ASK,
        }
    }
}

impl Recognizer for Gemini {
    fn name(&self) -> &str {
        &self.name
    }

    fn transcribe(&self, samples: Samples, rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        async move {
            let key = self.key.clone()?.unwrap_or_default();
            let mut file = vec![];
            wav::write(&mut file, &samples, rate);
            let payload = json!({
                "contents": [{"role": "user", "parts": [
                    {"inline_data": {"mime_type": "audio/wav", "data": STANDARD.encode(file)}},
                    {"text": self.prompt},
                ]}],
                "generationConfig": {"temperature": 0.0, "maxOutputTokens": 256},
            });
            let request = Request {
                url: &self.url,
                headers: &[("x-goog-api-key", key)],
                payload: &payload,
                timeout: Some(patience(&samples, rate)),
            };
            Ok(words(&self.http.post_json(request).await?))
        }
        .boxed_local()
    }
}

fn words(answer: &Value) -> String {
    let parts = list(&answer["candidates"]).flat_map(|candidate| list(&candidate["content"]["parts"]));
    let said = parts.filter(|part| part["thought"] != true);
    let text: String = said.filter_map(|part| part["text"].as_str()).collect();
    text.trim().to_owned()
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer, StubServer};
    use serde_json::json;

    use super::*;

    #[tokio::test]
    async fn asks_for_the_words_and_leaves_the_thoughts_out() {
        let said = json!({"candidates": [{"content": {"parts": [
            {"text": "They greet me.", "thought": true}, {"text": " Hola, "}, {"text": "mundo. "}
        ]}}]});
        let server = StubServer::start([Answer::ok(said.to_string()), Answer::ok(r#"{"candidates": [{}]}"#)]);
        let key = || Ok(Some("k-1".into()));
        let spanish = Gemini::new(&Http::new(), "models/gemini-x", "es", key(), &server.url("/v1beta"));
        assert_eq!(spanish.name(), "gemini:gemini-x");
        assert_eq!(
            spanish.transcribe([1, -2].into(), 16_000).await.unwrap(),
            "Hola, mundo."
        );
        let any = Gemini::new(&Http::new(), "", "", key(), &server.url("/v1beta"));
        assert_eq!(any.name(), "gemini:gemini-3.5-flash-lite");
        assert_eq!(any.transcribe([1, -2].into(), 16_000).await.unwrap(), "");

        let sent = server.requests();
        assert_eq!(sent[0].path, "/v1beta/models/gemini-x:generateContent");
        assert_eq!(sent[0].header("x-goog-api-key"), Some("k-1"));
        let ask =
            "Transcribe this audio verbatim. Return only the spoken words, or an empty string if there is no speech.";
        let audio = "UklGRigAAABXQVZFZm10IBAAAAABAAEAgD4AAAB9AAACABAAZGF0YQQAAAABAP7/";
        let body = |prompt: String| {
            json!({
                "contents": [{"role": "user", "parts": [
                    {"inline_data": {"mime_type": "audio/wav", "data": audio}},
                    {"text": prompt},
                ]}],
                "generationConfig": {"temperature": 0.0, "maxOutputTokens": 256},
            })
        };
        assert_eq!(sent[0].json(), body(format!("The speaker uses Spanish. {ask}")));
        assert_eq!(sent[1].json(), body(ask.into()));
    }

    #[tokio::test]
    async fn says_what_went_wrong() {
        let server = StubServer::start([Answer::status(429, "{}")]);
        let gemini = Gemini::new(&Http::new(), "m", "", Ok(Some("k".into())), &server.url(""));
        assert_eq!(
            gemini.transcribe([0].into(), 16_000).await,
            Err(SpeechError::Status(429))
        );
        let missing = SpeechError::MissingKey {
            service: "Gemini".into(),
            env: "GEMINI_API_KEY".into(),
        };
        let gemini = Gemini::new(&Http::new(), "m", "", Err(missing.clone()), &server.url(""));
        assert_eq!(gemini.transcribe([0].into(), 16_000).await, Err(missing));
        assert_eq!(server.requests().len(), 1);
    }
}
