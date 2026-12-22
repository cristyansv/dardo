//! DeepSeek's speech-to-text. It has one model, which hears the language itself.

use freefall_http::Http;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Recognizer, SpeechError};
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;

use super::{Key, form};
use crate::audio::seconds;

/// In seconds. The service refuses longer recordings, after the voice has
/// left this computer.
const LONGEST: f64 = 120.0;

pub struct DeepSeek {
    http: Http,
    url: String,
    key: Key,
}

impl DeepSeek {
    pub fn new(http: &Http, key: Key, base_url: &str) -> DeepSeek {
        DeepSeek {
            http: http.clone(),
            url: format!("{base_url}/v1/tools/asr"),
            key,
        }
    }
}

impl Recognizer for DeepSeek {
    fn name(&self) -> &str {
        "deepseek:asr"
    }

    fn transcribe(&self, samples: Samples, rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        async move {
            let key = self.key.clone()?;
            let seconds = seconds(&samples, rate);
            if seconds > LONGEST {
                // Rounded up, so the user never reads that 120 s is over 120 s.
                let (service, seconds, limit) = ("DeepSeek".into(), seconds.ceil(), LONGEST);
                return Err(SpeechError::TooLong {
                    service,
                    seconds,
                    limit,
                });
            }
            form::send(&self.http, &self.url, key, &[], &samples, rate).await
        }
        .boxed_local()
    }
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer, StubServer};

    use super::*;
    use crate::testing::form;

    #[tokio::test]
    async fn deepseek_takes_two_minutes_at_most() {
        let server = StubServer::start([Answer::ok(r#"{"text": "ok"}"#)]);
        let deepseek = DeepSeek::new(&Http::new(), Ok(Some("k-1".into())), &server.url(""));
        assert_eq!(deepseek.name(), "deepseek:asr");
        let too_long = deepseek.transcribe(vec![0; 1201].into(), 10).await;
        let (service, seconds, limit) = ("DeepSeek".into(), 121.0, 120.0);
        assert_eq!(
            too_long,
            Err(SpeechError::TooLong {
                service,
                seconds,
                limit
            })
        );
        assert!(server.requests().is_empty(), "nothing is sent");
        assert_eq!(deepseek.transcribe(vec![0; 1200].into(), 10).await.unwrap(), "ok");
        let sent = &server.requests()[0];
        assert_eq!(
            (sent.path.as_str(), sent.header("authorization")),
            ("/v1/tools/asr", Some("Bearer k-1"))
        );
        assert!(form(sent).starts_with("file=audio.wav:audio/wav:10 Hz:[0, 0,"));
    }
}
