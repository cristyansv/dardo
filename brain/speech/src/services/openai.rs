//! OpenAI's transcription endpoint, which many services and servers copy.

use freefall_http::Http;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Recognizer, SpeechError};
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;

use super::{Key, form};

pub struct OpenAi {
    http: Http,
    name: String,
    url: String,
    key: Key,
    model: String,
    language: String,
}

impl OpenAi {
    /// `language` is a code such as `es`; empty: the service hears it.
    pub fn new(http: &Http, vendor: &str, model: &str, language: &str, key: Key, base_url: &str) -> OpenAi {
        OpenAi {
            http: http.clone(),
            name: format!("{vendor}:{model}"),
            url: format!("{base_url}/audio/transcriptions"),
            key,
            model: model.into(),
            language: language.into(),
        }
    }
}

/// The fields the endpoint takes next to the recording.
pub fn fields<'a>(model: &'a str, language: &'a str) -> Vec<(&'a str, &'a str)> {
    let mut fields = vec![("model", model), ("response_format", "json")];
    if !language.is_empty() {
        // OpenAI's newest model takes a list of them instead.
        let listed = model.starts_with("gpt-transcribe");
        fields.push((if listed { "languages[]" } else { "language" }, language));
    }
    fields
}

impl Recognizer for OpenAi {
    fn name(&self) -> &str {
        &self.name
    }

    fn transcribe(&self, samples: Samples, rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        async move {
            let fields = fields(&self.model, &self.language);
            form::send(&self.http, &self.url, self.key.clone()?, &fields, &samples, rate).await
        }
        .boxed_local()
    }
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer, StubServer};

    use super::*;
    use crate::testing::form;

    fn key() -> Key {
        Ok(Some("k-1".into()))
    }

    #[tokio::test]
    async fn sends_the_form_openai_documents() {
        let server = StubServer::start([
            Answer::ok(r#"{"text": " Open the café menu.\n"}"#),
            Answer::ok(r#"{"text": null}"#),
        ]);
        let openai = OpenAi::new(
            &Http::new(),
            "openai",
            "gpt-transcribe",
            "pt",
            key(),
            &server.url("/v1"),
        );
        assert_eq!(openai.name(), "openai:gpt-transcribe");
        let samples: Samples = [1, -2, 3].into();
        assert_eq!(
            openai.transcribe(samples.clone(), 24_000).await.unwrap(),
            "Open the café menu."
        );
        // A server of the user's, without a key or a language.
        let own = OpenAi::new(&Http::new(), "openai-compatible", "w", "", Ok(None), &server.url("/v1"));
        assert_eq!(own.transcribe(samples, 16_000).await.unwrap(), "");

        let sent = server.requests();
        assert!(
            sent.iter()
                .all(|r| (r.method.as_str(), r.path.as_str()) == ("POST", "/v1/audio/transcriptions"))
        );
        assert_eq!(
            sent.iter().map(|r| r.header("authorization")).collect::<Vec<_>>(),
            [Some("Bearer k-1"), None]
        );
        assert_eq!(
            form(&sent[0]),
            "model=gpt-transcribe response_format=json languages[]=pt file=audio.wav:audio/wav:24000 Hz:[1, -2, 3]"
        );
        assert_eq!(
            form(&sent[1]),
            "model=w response_format=json file=audio.wav:audio/wav:16000 Hz:[1, -2, 3]"
        );
    }

    #[tokio::test]
    async fn an_answer_without_a_transcript_is_an_error() {
        let unusable = [r#"["a list"]"#, r#"{"text": 7}"#, "<html>"].map(Answer::ok);
        let server = StubServer::start([Answer::status(401, "{}")].into_iter().chain(unusable));
        let openai = OpenAi::new(&Http::new(), "openai", "m", "", key(), &server.url(""));
        let samples: Samples = [0; 8].into();
        assert_eq!(
            openai.transcribe(samples.clone(), 16_000).await,
            Err(SpeechError::Status(401))
        );
        for _ in 0..3 {
            let answer = openai.transcribe(samples.clone(), 16_000).await;
            assert!(matches!(answer, Err(SpeechError::Other(_))), "{answer:?}");
        }
    }

    #[tokio::test]
    async fn without_its_key_nothing_is_sent() {
        let server = StubServer::start([Answer::ok("{}")]);
        let missing = SpeechError::MissingKey {
            service: "OpenAI".into(),
            env: "OPENAI_API_KEY".into(),
        };
        let openai = OpenAi::new(&Http::new(), "openai", "m", "", Err(missing.clone()), &server.url(""));
        assert_eq!(openai.transcribe([0; 8].into(), 16_000).await, Err(missing));
        assert!(server.requests().is_empty());
    }
}
