//! A WebSocket to a service.

use std::time::Duration;

use freefall_http::Http;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use url::Url;

const OPENS_WITHIN: Duration = Duration::from_secs(10);
/// Of one message, in bytes.
const LARGEST: usize = 16 << 20;

/// Both directions of a connection.
pub trait Stream: AsyncRead + AsyncWrite + Unpin {}

impl<T: AsyncRead + AsyncWrite + Unpin> Stream for T {}

pub type Socket = WebSocketStream<Box<dyn Stream>>;

/// `key`: the header with it. The error is safe to show.
pub async fn open(http: &Http, url: &str, key: (&str, &str)) -> Result<Socket, String> {
    let nonce = generate_key();
    let request = http
        .upgrade(url)
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", &nonce)
        .header(key.0, key.1);
    let host = host(url);
    let answer = timeout(OPENS_WITHIN, http.send(request)).await;
    let answer = answer
        .map_err(|_| format!("{host} did not answer in time"))?
        .map_err(|e| e.to_string())?;
    let accepted = answer.headers().get("sec-websocket-accept");
    let is_open = answer.status().as_u16() == 101
        && accepted.is_some_and(|key| key.as_bytes() == derive_accept_key(nonce.as_bytes()).as_bytes());
    if !is_open {
        return Err(format!("{host} did not open a WebSocket"));
    }
    let connection = answer.upgrade().await;
    let connection = connection.map_err(|_| format!("{host} closed the connection"))?;
    Ok(over(Box::new(connection)).await)
}

/// The socket over a connection that both ends agreed to use for one.
pub async fn over(connection: Box<dyn Stream>) -> Socket {
    let config = WebSocketConfig::default()
        .max_message_size(Some(LARGEST))
        .max_frame_size(Some(LARGEST));
    WebSocketStream::from_raw_socket(connection, Role::Client, Some(config)).await
}

/// All of an address that is shown: the rest may hold a secret.
pub fn host(url: &str) -> String {
    let url = Url::parse(url).ok();
    url.as_ref().and_then(Url::host_str).unwrap_or("the service").to_owned()
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer, StubServer};
    use futures_util::future::join;
    use futures_util::{SinkExt, StreamExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_hdr_async;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

    use super::*;

    #[tokio::test]
    async fn opens_with_the_key_in_a_header() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1/realtime?model=m", listener.local_addr().unwrap());
        let server = async {
            let mut asked = None;
            let note = |request: &Request, response: Response| {
                let header = |name: &str| request.headers()[name].to_str().unwrap().to_owned();
                asked = Some((
                    request.uri().to_string(),
                    header("x-goog-api-key"),
                    header("user-agent"),
                ));
                Ok(response)
            };
            let mut socket = accept_hdr_async(listener.accept().await.unwrap().0, note)
                .await
                .unwrap();
            let message = socket.next().await.unwrap().unwrap();
            socket.send(message).await.unwrap();
            asked.unwrap()
        };
        let http = Http::new();
        let client = async {
            let mut socket = open(&http, &url, ("x-goog-api-key", "k1")).await.unwrap();
            // More than one packet.
            let sent = Message::text("x".repeat(300_000));
            socket.send(sent.clone()).await.unwrap();
            assert_eq!(socket.next().await.unwrap().unwrap(), sent);
        };
        let ((path, key, agent), ()) = join(server, client).await;
        assert_eq!((&*path, &*key), ("/v1/realtime?model=m", "k1"));
        assert!(agent.starts_with("freefall/"), "{agent}");
    }

    #[tokio::test]
    async fn says_why_it_does_not_open() {
        let switch = Answer::status(101, "")
            .header("connection", "upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-accept", "of another key");
        let refused = Answer::status(401, r#"{"error": {"message": "no such key", "code": "bad_key"}}"#);
        let server = StubServer::start([refused, Answer::ok("hello"), switch]);
        let http = Http::new();
        for why in [
            "HTTP 401 from 127.0.0.1: no such key (bad_key)",
            "127.0.0.1 did not open a WebSocket",
            "127.0.0.1 did not open a WebSocket",
        ] {
            let error = open(&http, &server.url("/live"), ("authorization", "Bearer k1")).await;
            assert_eq!(error.err().as_deref(), Some(why));
        }
        let nobody = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/live", nobody.local_addr().unwrap());
        drop(nobody);
        let error = open(&http, &url, ("authorization", "Bearer k1")).await;
        assert_eq!(error.err().as_deref(), Some("127.0.0.1 could not be reached"));
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_wait_for_ever() {
        let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/live", silent.local_addr().unwrap());
        let error = open(&Http::new(), &url, ("authorization", "Bearer k1")).await;
        assert_eq!(error.err().as_deref(), Some("127.0.0.1 did not answer in time"));
    }
}
