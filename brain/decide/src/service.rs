//! One request to a decision service, and what its failure means: a service
//! that is away or busy is not one that answered with nothing usable.

use std::time::Duration;

use freefall_http::{Http, HttpError, Problem, Request};
use freefall_kernel::decider::DecideError;
use serde::Serialize;
use serde_json::Value;

use crate::answers::unusable;

pub struct Service {
    http: Http,
    /// As messages call it. They never hold its address, the key or a word of
    /// the reply.
    name: &'static str,
    url: String,
    /// `None`: a server of the user's own, which takes none.
    key: Option<Key>,
    /// For the whole answer.
    patience: Duration,
}

pub struct Key {
    pub header: &'static str,
    pub value: Option<String>,
    /// What to tell the user who has none. Nothing is sent then.
    pub missing: &'static str,
}

impl Service {
    /// A service for everybody, on the other side of the network.
    pub fn hosted(http: &Http, name: &'static str, url: String, key: Key) -> Service {
        Service {
            http: http.clone(),
            name,
            url,
            key: Some(key),
            patience: Duration::from_secs(30),
        }
    }

    /// A server of the user's own.
    pub fn own(http: &Http, name: &'static str, url: String) -> Service {
        Service {
            http: http.clone(),
            name,
            url,
            key: None,
            patience: Duration::from_secs(10),
        }
    }

    /// The JSON it answers with.
    pub async fn ask<P: Serialize>(
        &self,
        headers: &[(&'static str, String)],
        payload: &P,
    ) -> Result<Value, DecideError> {
        let mut headers = headers.to_vec();
        if let Some(key) = &self.key {
            let value = key.value.clone();
            let value = value.ok_or_else(|| DecideError::Unreachable(key.missing.into()))?;
            headers.push((key.header, value));
        }
        let request = Request {
            url: &self.url,
            headers: &headers,
            payload,
            timeout: Some(self.patience),
        };
        self.http.post_json(request).await.map_err(|e| self.failed(&e))
    }

    pub fn unusable(&self, why: &str) -> DecideError {
        unusable(self.name, why)
    }

    fn failed(&self, error: &HttpError) -> DecideError {
        let name = self.name;
        let away = |what| DecideError::Unreachable(format!("{name} {what}"));
        match error.problem {
            Problem::Status { code, .. } if self.key.is_some() => refused(name, code),
            // Nobody else keeps a server of the user's own busy: it is broken.
            Problem::Status { code, .. } => DecideError::Malformed(status(name, code)),
            Problem::Unusable => self.unusable("it is not JSON"),
            Problem::TimedOut => away("did not answer in time"),
            Problem::Unreachable => away("could not be reached"),
            Problem::Network => away("closed the connection"),
        }
    }
}

/// An error status from a service for everybody. Busy, rate limited or down is
/// as good as away, and a key it refuses as good as none; any other is an
/// answer that nobody can use.
pub fn refused(name: &str, code: u16) -> DecideError {
    let message = status(name, code);
    if matches!(code, 401 | 408 | 429) || code >= 500 {
        DecideError::Unreachable(message)
    } else {
        DecideError::Malformed(message)
    }
}

fn status(name: &str, code: u16) -> String {
    format!("{name} answered HTTP {code}")
}

pub fn bearer(key: &str) -> String {
    format!("Bearer {key}")
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer, StubServer};
    use serde_json::json;

    use super::DecideError::{Malformed, Unreachable};
    use super::*;

    fn key(value: Option<&str>) -> Key {
        Key {
            header: "authorization",
            value: value.map(bearer),
            missing: "no key (set A_KEY)",
        }
    }

    async fn error(service: &Service) -> DecideError {
        service.ask(&[], &json!({})).await.unwrap_err()
    }

    #[tokio::test]
    async fn sends_the_key_and_the_headers_of_the_request() {
        let server = StubServer::start([Answer::ok("{\"a\": 1}"), Answer::ok("{}")]);
        let http = Http::new();
        let hosted = Service::hosted(&http, "Oracle", server.url("/v1/ask"), key(Some("k")));
        let reply = hosted.ask(&[("x-images", "true".into())], &json!({"q": 2})).await;
        assert_eq!(reply, Ok(json!({"a": 1})));
        let own = Service::own(&http, "Oracle", server.url("/v1/ask"));
        assert_eq!(own.ask(&[], &json!({})).await, Ok(json!({})));
        let sent = server.requests();
        assert_eq!((sent[0].method.as_str(), sent[0].path.as_str()), ("POST", "/v1/ask"));
        assert_eq!(sent[0].json(), json!({"q": 2}));
        assert_eq!(sent[0].header("authorization"), Some("Bearer k"));
        assert_eq!(sent[0].header("x-images"), Some("true"));
        assert_eq!(sent[1].header("authorization"), None);
    }

    #[tokio::test]
    async fn without_its_key_nothing_is_sent() {
        let server = StubServer::start([Answer::ok("{}")]);
        let hosted = Service::hosted(&Http::new(), "Oracle", server.url("/"), key(None));
        assert_eq!(error(&hosted).await, Unreachable("no key (set A_KEY)".into()));
        assert!(server.requests().is_empty());
    }

    /// The offline check stands in for a service that is away or busy. One
    /// that answered with nothing usable makes the gate ask.
    #[tokio::test]
    async fn away_is_not_the_same_as_broken() {
        let body = r#"{"error": {"message": "bad key sk-secret"}}"#;
        let codes = [401, 408, 429, 500, 503, 400, 404, 422];
        let answers = || codes.map(|code| Answer::status(code, body));
        let http = Http::new();
        let (shared, mine) = (StubServer::start(answers()), StubServer::start(answers()));
        let hosted = Service::hosted(&http, "Oracle", shared.url("/"), key(Some("k")));
        let own = Service::own(&http, "Oracle", mine.url("/"));
        for code in codes {
            let message = format!("Oracle answered HTTP {code}");
            let expected = if matches!(code, 401 | 408 | 429 | 500 | 503) {
                Unreachable(message.clone())
            } else {
                Malformed(message.clone())
            };
            assert_eq!(error(&hosted).await, expected);
            assert_eq!(error(&own).await, Malformed(message));
        }
    }

    #[tokio::test]
    async fn says_what_happened_without_the_address_or_the_reply() {
        let http = Http::new();
        let service = |url| Service::hosted(&http, "Oracle", url, key(Some("k")));
        let gone = StubServer::start([]);
        let html = StubServer::start([Answer::ok("<html>gateway</html>"), Answer::ok("")]);
        let slow = StubServer::start([Answer::ok("{}").after(Duration::from_secs(5))]);
        let mut impatient = service(slow.url("/"));
        impatient.patience = Duration::from_millis(50);
        for (service, expected) in [
            (
                &service(gone.url("/")),
                Unreachable("Oracle could not be reached".into()),
            ),
            (&impatient, Unreachable("Oracle did not answer in time".into())),
            (
                &service(html.url("/")),
                Malformed("Oracle sent no usable answers: it is not JSON".into()),
            ),
            (
                &service(html.url("/")),
                Malformed("Oracle sent no usable answers: it is not JSON".into()),
            ),
        ] {
            assert_eq!(error(service).await, expected);
        }
    }
}
