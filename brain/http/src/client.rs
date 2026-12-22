//! Requests over pooled connections.

use std::time::Duration;

use async_stream::try_stream;
use freefall_kernel::config::is_loopback_url;
use freefall_kernel::model::StreamTiming;
use futures_util::{Stream, StreamExt};
use reqwest::{Client, RequestBuilder, Response, redirect::Policy};
use serde::Serialize;
use serde_json::Value;
use url::Url;

use crate::error::{HttpError, Problem};
use crate::events::EventParser;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Between two pieces of a reply, the first one included.
const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// A model server on this computer may need minutes to read a screenshot
/// before its first word. Nothing is billed and nothing leaves the machine;
/// the task's own time limit still ends a run that takes too long.
const LOCAL_READ_TIMEOUT: Duration = Duration::from_secs(300);
const USER_AGENT: &str = concat!("freefall/", env!("CARGO_PKG_VERSION"));

#[derive(Debug)]
pub struct Request<'a, P: ?Sized = Value> {
    pub url: &'a str,
    pub headers: &'a [(&'a str, String)],
    /// Written straight into the body. A type of its own instead of a `Value`
    /// saves a copy of every text and screenshot in it.
    pub payload: &'a P,
    /// For the whole answer, on top of the client's own limits.
    pub timeout: Option<Duration>,
}

impl<P: ?Sized> Clone for Request<'_, P> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<P: ?Sized> Copy for Request<'_, P> {}

/// Cheap to clone: clones share the pooled connections.
#[derive(Debug, Clone)]
pub struct Http {
    services: Client,
    /// For servers on this computer: more patience, and never through a proxy.
    local: Client,
    /// Without HTTP/2, which shares a connection between requests and so can
    /// never hand it over.
    upgrades: Client,
}

impl Http {
    pub fn new() -> Http {
        let client = |read| {
            Client::builder()
                .user_agent(USER_AGENT)
                .connect_timeout(CONNECT_TIMEOUT)
                .read_timeout(read)
                // A redirect could carry a key or a screenshot to another host.
                .redirect(Policy::none())
        };
        Http {
            services: client(READ_TIMEOUT).build().expect("the TLS library starts"),
            upgrades: client(READ_TIMEOUT)
                .http1_only()
                .build()
                .expect("the TLS library starts"),
            local: client(LOCAL_READ_TIMEOUT)
                .no_proxy()
                .build()
                .expect("the TLS library starts"),
        }
    }

    fn client(&self, url: &str) -> &Client {
        if is_loopback_url(url) {
            &self.local
        } else {
            &self.services
        }
    }

    /// A POST for bodies that are not JSON, such as audio in a form.
    pub fn post(&self, url: &str) -> RequestBuilder {
        self.client(url).post(url)
    }

    pub fn get(&self, url: &str) -> RequestBuilder {
        self.client(url).get(url)
    }

    /// The request that turns its connection into something else, such as a
    /// WebSocket. The answer to it is that connection ([`Response::upgrade`]).
    pub fn upgrade(&self, url: &str) -> RequestBuilder {
        let client = if is_loopback_url(url) {
            &self.local
        } else {
            &self.upgrades
        };
        client.get(url)
    }

    /// The answer to any request, or the error a status of 400 and up means.
    pub async fn send(&self, request: RequestBuilder) -> Result<Response, HttpError> {
        let (client, request) = request.build_split();
        let request = request.map_err(|_| HttpError::new(Problem::Unusable, "the request could not be built"))?;
        let host = host_of(request.url());
        let answer = client
            .execute(request)
            .await
            .map_err(|e| HttpError::transport(&host, &e))?;
        let code = answer.status().as_u16();
        if code < 400 {
            return Ok(answer);
        }
        let retry_after = answer
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(retry_seconds);
        let body = answer.bytes().await.map_err(|e| HttpError::transport(&host, &e))?;
        Err(HttpError::status(&host, code, retry_after, &body))
    }

    async fn open<P: Serialize + ?Sized>(&self, request: Request<'_, P>) -> Result<Response, HttpError> {
        let mut post = self.post(request.url).json(request.payload);
        for (name, value) in request.headers {
            post = post.header(*name, value);
        }
        if let Some(limit) = request.timeout {
            post = post.timeout(limit);
        }
        self.send(post).await
    }

    pub async fn post_json<P: Serialize + ?Sized>(&self, request: Request<'_, P>) -> Result<Value, HttpError> {
        json_body(self.open(request).await?).await
    }

    /// Each event's JSON object as it arrives. Dropping the stream closes the
    /// request.
    pub fn events<'a, P: Serialize + ?Sized>(
        &'a self,
        request: Request<'a, P>,
        timing: &'a StreamTiming,
    ) -> impl Stream<Item = Result<Value, HttpError>> + 'a {
        try_stream! {
            let answer = self.open(request).await?;
            timing.mark_headers();
            let host = host_of(answer.url());
            let kind = content_type(&answer);
            let mut body = answer.bytes_stream();
            let mut parser = EventParser::default();
            while !parser.is_done() {
                let Some(piece) = body.next().await else { break };
                for event in parser.push(&piece.map_err(|e| HttpError::transport(&host, &e))?) {
                    yield event;
                }
            }
            for event in parser.finish() {
                yield event;
            }
            if !parser.saw_data() {
                let why = format!("{host} sent no stream events (reply type {kind})");
                Err(HttpError::new(Problem::Unusable, why))?;
            }
        }
    }
}

impl Default for Http {
    fn default() -> Http {
        Http::new()
    }
}

pub async fn json_body(answer: Response) -> Result<Value, HttpError> {
    let host = host_of(answer.url());
    let body = answer.bytes().await.map_err(|e| HttpError::transport(&host, &e))?;
    serde_json::from_slice(&body)
        .map_err(|_| HttpError::new(Problem::Unusable, format!("{host} sent a reply that is not JSON")))
}

fn host_of(url: &Url) -> String {
    url.host_str().unwrap_or("the server").to_owned()
}

fn content_type(answer: &Response) -> String {
    let whole = answer
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let kind = whole.split(';').next().unwrap_or("").trim();
    if kind.is_empty() {
        "no content type".into()
    } else {
        kind.to_owned()
    }
}

/// `Retry-After` in seconds; its date form is ignored.
fn retry_seconds(value: &str) -> Option<f64> {
    value.trim().parse().ok().filter(|s: &f64| s.is_finite() && *s >= 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Answer, StubServer};
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn read_events(server: &StubServer) -> Result<Vec<Value>, HttpError> {
        let http = Http::new();
        let url = server.url("/v1/chat");
        let timing = StreamTiming::start();
        let request = Request {
            url: &url,
            headers: &[],
            payload: &json!({}),
            timeout: None,
        };
        let events = http.events(request, &timing);
        futures_util::pin_mut!(events);
        let mut out = vec![];
        while let Some(event) = events.next().await {
            out.push(event?);
        }
        assert!(timing.headers().is_some());
        Ok(out)
    }

    #[tokio::test]
    async fn streams_events_and_sends_what_it_was_given() {
        let server = StubServer::start([Answer::ok("data: {\"n\": 1}\n\ndata: [DONE]\n\n")]);
        assert_eq!(read_events(&server).await.unwrap(), [json!({"n": 1})]);
        let sent = &server.requests()[0];
        assert_eq!((sent.path.as_str(), sent.json()), ("/v1/chat", json!({})));
        assert!(sent.header("user-agent").unwrap().starts_with("freefall/"));
    }

    #[tokio::test]
    async fn a_reply_without_events_is_an_error() {
        let server = StubServer::start([Answer::ok("{}").header("content-type", "application/json; x=1")]);
        let e = read_events(&server).await.unwrap_err();
        assert_eq!(
            e.to_string(),
            "127.0.0.1 sent no stream events (reply type application/json)"
        );
    }

    #[tokio::test]
    async fn an_error_status_keeps_its_message_and_wait() {
        let body = r#"{"error": {"message": "slow down"}}"#;
        let server = StubServer::start([Answer::status(429, body).header("retry-after", "3")]);
        let url = server.url("/x");
        let request = Request {
            url: &url,
            headers: &[],
            payload: &json!({}),
            timeout: None,
        };
        let e = Http::new().post_json(request).await.unwrap_err();
        assert_eq!(
            e.problem,
            Problem::Status {
                code: 429,
                retry_after: Some(3.0)
            }
        );
        assert_eq!(e.to_string(), "HTTP 429 from 127.0.0.1: slow down");
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed() {
        let other = StubServer::start([Answer::ok("{}")]);
        let server = StubServer::start([Answer::status(302, "").header("location", &other.url("/"))]);
        let url = server.url("/x");
        let request = Request {
            url: &url,
            headers: &[],
            payload: &json!({}),
            timeout: None,
        };
        assert_eq!(
            Http::new().post_json(request).await.unwrap_err().problem,
            Problem::Unusable
        );
        assert!(other.requests().is_empty());
    }

    #[tokio::test]
    async fn says_when_nobody_answers_or_the_answer_is_late() {
        let http = Http::new();
        let ask = |url: String, timeout| {
            let http = http.clone();
            async move {
                http.post_json(Request {
                    url: &url,
                    headers: &[],
                    payload: &json!({}),
                    timeout,
                })
                .await
                .unwrap_err()
            }
        };
        let gone = StubServer::start([]).url("/x");
        assert_eq!(ask(gone, None).await.problem, Problem::Unreachable);
        let slow = StubServer::start([Answer::ok("{}").after(Duration::from_secs(5))]);
        assert_eq!(
            ask(slow.url("/x"), Some(Duration::from_millis(50))).await.problem,
            Problem::TimedOut
        );
    }

    #[tokio::test]
    async fn a_connection_can_become_something_else() {
        let switch = Answer::status(101, "")
            .header("connection", "upgrade")
            .header("upgrade", "echo");
        let server = StubServer::start([switch, Answer::ok("raw")]);
        let http = Http::new();
        let request = http
            .upgrade(&server.url("/live"))
            .header("connection", "upgrade")
            .header("upgrade", "echo");
        let answer = http.send(request).await.unwrap();
        assert_eq!(answer.status().as_u16(), 101);
        let mut raw = answer.upgrade().await.unwrap();
        // From here on nothing stands between the two ends.
        raw.write_all(b"HELLO there\r\n\r\n").await.unwrap();
        let mut heard = [0; 19];
        raw.read_exact(&mut heard).await.unwrap();
        assert_eq!(&heard, b"HTTP/1.1 200 Stub\r\n");
        let asked: Vec<_> = server.requests().into_iter().map(|r| (r.method, r.path)).collect();
        assert_eq!(
            asked,
            [("GET".into(), "/live".into()), ("HELLO".into(), "there".into())]
        );
    }

    #[test]
    fn reads_only_seconds_to_wait() {
        assert_eq!(retry_seconds(" 1.5 "), Some(1.5));
        for bad in ["", "-1", "inf", "NaN", "Wed, 21 Oct 2026 07:28:00 GMT"] {
            assert_eq!(retry_seconds(bad), None, "{bad}");
        }
    }
}
