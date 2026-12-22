//! The user's own Whisper server on this computer, such as whisper.cpp's.
//!
//! The voice stays here: the address must be this computer's, a redirect is
//! never followed, no proxy is asked (`Http` sees to both) and no key is sent.

use std::time::Duration;

use freefall_http::{Http, Problem, json_body};
use freefall_kernel::config::ConfigError;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Recognizer, SpeechError};
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use url::{Host, Url};

use super::{form, openai, patience};
use crate::audio::resampled;

/// What Whisper models take.
const RATE: u32 = 16_000;
/// whisper.cpp ignores the name; faster-whisper's servers want a real one.
const DEFAULT_MODEL: &str = "whisper-1";
/// It may run on the processor alone, so it gets this on top.
const MORE_PATIENCE: Duration = Duration::from_secs(30);

pub struct WhisperServer {
    http: Http,
    base: Url,
    name: String,
    model: String,
    language: String,
}

/// What a look at the server found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerState {
    Answers,
    /// It is there, and answers a plain request with this error status.
    AnswersWith(u16),
    Redirects,
    NotRunning,
}

impl WhisperServer {
    pub fn new(http: &Http, base_url: &str, model: &str, language: &str) -> Result<WhisperServer, ConfigError> {
        let model = if model.is_empty() { DEFAULT_MODEL } else { model };
        Ok(WhisperServer {
            http: http.clone(),
            base: on_this_computer(base_url).map_err(ConfigError::new)?,
            name: format!("whisper-local:{model}"),
            model: model.into(),
            language: language.into(),
        })
    }

    fn url(&self, path: &str) -> Url {
        let mut url = self.base.clone();
        url.set_path(&format!("{}{path}", self.base.path().trim_end_matches('/')));
        url
    }

    /// Whether it answers: asks for its models, or else its front page, and
    /// sends no audio.
    pub async fn look(&self) -> ServerState {
        let mut front = self.base.clone();
        front.set_path("/");
        front.set_query(None);
        let mut state = ServerState::NotRunning;
        for url in [self.url("/models"), front] {
            let request = self.http.get(url.as_str()).timeout(Duration::from_secs(1));
            match self.http.send(request).await {
                Ok(answer) if answer.status().is_redirection() => return ServerState::Redirects,
                Ok(_) => return ServerState::Answers,
                Err(e) => match e.code() {
                    Some(code) => state = ServerState::AnswersWith(code),
                    None => return ServerState::NotRunning,
                },
            }
        }
        state
    }
}

impl Recognizer for WhisperServer {
    fn name(&self) -> &str {
        &self.name
    }

    fn transcribe(&self, samples: Samples, rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        // The app shows these on one line of 40 characters.
        let failed = |why: String| SpeechError::Local(why);
        async move {
            let samples: Vec<i16> = resampled(&samples, rate, RATE).map(|x| x as i16).collect();
            let fields = openai::fields(&self.model, &self.language);
            let request = self.http.post(self.url("/audio/transcriptions").as_str());
            let request = request
                .header("content-type", form::TYPE)
                .timeout(MORE_PATIENCE + patience(&samples, RATE));
            let answer = self.http.send(request.body(form::body(&fields, &samples, RATE))).await;
            let answer = answer.map_err(|e| match e.problem {
                // Without its words, which can repeat what was said.
                Problem::Status { code, .. } => failed(format!("Local Whisper error (HTTP {code}).")),
                Problem::TimedOut => failed("Local Whisper took too long.".into()),
                _ => failed("No local Whisper server. See Settings.".into()),
            })?;
            if answer.status().is_redirection() {
                let code = answer.status().as_u16();
                return Err(failed(format!("Local Whisper redirected (HTTP {code}).")));
            }
            let text = json_body(answer).await.ok().as_ref().and_then(form::text);
            text.ok_or_else(|| failed("Local Whisper answer unreadable.".into()))
        }
        .boxed_local()
    }
}

/// Only an address will do: a name such as `localhost` could be pointed at
/// another computer in `/etc/hosts`.
fn on_this_computer(base_url: &str) -> Result<Url, String> {
    let url = Url::parse(base_url)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"));
    let url = url.ok_or("local speech-to-text URL must be like http://127.0.0.1:8178/v1")?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("local speech-to-text URL must not carry a user name or password".into());
    }
    let is_here = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    if !is_here {
        let host = url.host_str().unwrap_or("");
        return Err(format!(
            "local speech-to-text must listen on 127.0.0.1 (this computer only), got host '{host}'"
        ));
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer, StubServer};

    use super::*;
    use crate::testing::form;

    fn at(base_url: &str) -> WhisperServer {
        WhisperServer::new(&Http::new(), base_url, "", "es").unwrap()
    }

    /// What the user reads when the server answers like this.
    async fn message(server: &StubServer) -> String {
        let answer = at(&server.url("/someone/v1?token=t"))
            .transcribe([0; 1600].into(), 16_000)
            .await;
        match answer {
            Err(SpeechError::Local(message)) => message,
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn hears_the_recording_at_the_rate_of_whisper() {
        let server = StubServer::start([Answer::ok(r#"{"text": " Abre una pestaña nueva. "}"#)]);
        let whisper = at(&server.url("/v1/"));
        assert_eq!(whisper.name(), "whisper-local:whisper-1");
        let samples = vec![16; 24].into();
        assert_eq!(
            whisper.transcribe(samples, 24_000).await.unwrap(),
            "Abre una pestaña nueva."
        );
        let sent = &server.requests()[0];
        assert_eq!(
            (sent.path.as_str(), sent.header("authorization")),
            ("/v1/audio/transcriptions", None)
        );
        let sixteens = vec!["16"; 16].join(", ");
        let expected = "model=whisper-1 response_format=json language=es file=audio.wav:audio/wav:16000 Hz:";
        assert_eq!(form(sent), format!("{expected}[{sixteens}]"));
    }

    #[test]
    fn only_an_address_of_this_computer_will_do() {
        for url in [
            "http://127.0.0.1:8178/v1",
            "http://[::1]:8178/v1",
            "http://127.0.0.2:9/v1",
        ] {
            assert!(WhisperServer::new(&Http::new(), url, "", "").is_ok(), "{url}");
        }
        for (url, why) in [
            (
                "http://localhost:8178/v1",
                "must listen on 127.0.0.1 (this computer only), got host 'localhost'",
            ),
            ("http://10.0.0.5:8178/v1", "got host '10.0.0.5'"),
            ("http://0.0.0.0:8178/v1", "got host '0.0.0.0'"),
            ("https://whisper.example.com/v1", "got host 'whisper.example.com'"),
            ("ftp://127.0.0.1/v1", "URL must be like http://127.0.0.1:8178/v1"),
            ("not a url", "URL must be like http://127.0.0.1:8178/v1"),
            ("", "URL must be like http://127.0.0.1:8178/v1"),
            (
                "http://someone:pass@127.0.0.1:8178/v1",
                "URL must not carry a user name or password",
            ),
        ] {
            let error = WhisperServer::new(&Http::new(), url, "", "").err().unwrap().to_string();
            assert!(
                error.starts_with("local speech-to-text ") && error.ends_with(why),
                "{url}: {error}"
            );
            assert!(!error.contains("pass@"), "{error}");
        }
    }

    #[tokio::test]
    async fn says_in_a_few_words_what_went_wrong() {
        let nobody = message(&StubServer::start([])).await;
        assert_eq!(nobody, "No local Whisper server. See Settings.");
        // The line the app shows has room for 40 characters.
        assert!(nobody.len() <= 40);

        let target = StubServer::start([Answer::ok(r#"{"text": "no"}"#)]);
        let to = target.url("/v1/audio/transcriptions");
        let bounce = StubServer::start([Answer::status(307, "").header("location", &to)]);
        assert_eq!(message(&bounce).await, "Local Whisper redirected (HTTP 307).");
        assert!(target.requests().is_empty(), "a redirect could carry the voice away");

        // Never the server's own words: they can repeat what was said.
        let broken = StubServer::start([Answer::status(503, r#"{"error": "said: my secret"}"#)]);
        assert_eq!(message(&broken).await, "Local Whisper error (HTTP 503).");
        for body in ["not json", r#"["a list"]"#, r#"{"text": 7}"#] {
            assert_eq!(
                message(&StubServer::start([Answer::ok(body)])).await,
                "Local Whisper answer unreadable."
            );
        }
    }

    #[tokio::test]
    async fn a_look_sends_no_audio() {
        let missing = || Answer::status(404, "");
        let elsewhere = Answer::status(302, "").header("location", "http://example.com/");
        for (answers, state, asked) in [
            (vec![Answer::ok("{}")], ServerState::Answers, vec!["/v1/models"]),
            // whisper.cpp has no list of models, only a page.
            (
                vec![missing(), Answer::ok("page")],
                ServerState::Answers,
                vec!["/v1/models", "/"],
            ),
            (
                vec![missing(), missing()],
                ServerState::AnswersWith(404),
                vec!["/v1/models", "/"],
            ),
            (vec![elsewhere], ServerState::Redirects, vec!["/v1/models"]),
            (vec![], ServerState::NotRunning, vec![]),
        ] {
            let server = StubServer::start(answers);
            assert_eq!(at(&server.url("/v1")).look().await, state);
            let sent = server.requests();
            assert!(sent.iter().all(|r| r.method == "GET" && r.body.is_empty()));
            assert_eq!(sent.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), asked);
        }
    }
}
