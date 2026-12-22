//! The apps that are connected, over a WebSocket or in this program.

use std::cell::RefCell;
use std::convert::Infallible;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::connection::Message;
use freefall_kernel::job::unless;
use freefall_protocol::SESSION_PATH;
use freefall_protocol::brain::{ClientEvent, Incoming, SessionCreate};
use futures_util::future::join;
use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::unbounded_channel;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::http::header::ORIGIN;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, Message as Frame};
use tokio_tungstenite::{WebSocketStream, accept_hdr_async_with_config};

use crate::doors::keep_open;
use crate::owner::{Owner, Standing};
use crate::session::{Session, Shared};

/// Of a message: a screenshot is the largest.
const MAX_MESSAGE: usize = 8 << 20;
/// How long an app may take to say what it wants.
const INTRODUCES_WITHIN: Duration = Duration::from_secs(10);

type Socket = WebSocketStream<TcpStream>;

pub struct Apps {
    shared: Shared,
    /// `None`: somebody started this brain by hand, and any app may use it.
    owner: Option<Owner>,
    sessions: RefCell<Vec<Rc<Session>>>,
}

impl Apps {
    pub fn new(shared: Shared, owner: Option<Owner>) -> Apps {
        Apps {
            shared,
            owner,
            sessions: RefCell::default(),
        }
    }

    pub fn home(&self) -> PathBuf {
        self.shared.config.env.home()
    }

    pub fn sessions(&self) -> Vec<Rc<Session>> {
        self.sessions.borrow().clone()
    }

    pub async fn welcome(self: Rc<Self>, door: TcpListener) -> Infallible {
        let serve = |(stream, _)| {
            let apps = self.clone();
            async move { apps.serve(stream).await }
        };
        keep_open(async || door.accept().await, serve).await
    }

    async fn serve(&self, stream: TcpStream) {
        // Its messages are small and somebody waits for each.
        let _ = stream.set_nodelay(true);
        // An app looks whether a brain is there by connecting and leaving
        // again.
        let Ok((socket, path)) = greet(stream).await else {
            return;
        };
        let (mut to_app, mut from_app) = socket.split();
        let hear = async || {
            loop {
                match from_app.next().await?.ok()? {
                    Frame::Text(text) => return Some(Message::Text(text.as_str().into())),
                    Frame::Binary(media) => return Some(Message::Media(media.into())),
                    _ => {}
                }
            }
        };
        let tell = async |message| {
            let frame = match message {
                Message::Text(text) => Frame::text(text),
                Message::Media(media) => Frame::binary(media),
            };
            // Hearing it ends as well when the app is gone.
            let _ = to_app.send(frame).await;
        };
        let served = match path == SESSION_PATH {
            true => self.attend(hear, tell, |asked| self.who_is(asked)).await,
            false => Err("expected /v1/session"),
        };
        let goodbye = served.err().map(|why| CloseFrame {
            code: CloseCode::Policy,
            reason: why.into(),
        });
        let _ = to_app.send(Frame::Close(goodbye)).await;
    }

    /// An app that came from outside.
    fn who_is(&self, asked: &SessionCreate) -> Result<Standing, &'static str> {
        let Some(owner) = &self.owner else {
            return Ok(Standing::Guest);
        };
        match owner.recognize(asked) {
            Some(proof) => Ok(Standing::Owner(Some(proof))),
            None => Err("this brain serves only the app that started it"),
        }
    }

    /// Until the app leaves, which is when there is nothing more to hear. The
    /// error says why it gets no session.
    pub async fn attend(
        &self,
        mut hear: impl AsyncFnMut() -> Option<Message>,
        mut tell: impl AsyncFnMut(Message),
        who: impl FnOnce(&SessionCreate) -> Result<Standing, &'static str>,
    ) -> Result<(), &'static str> {
        const INVALID: &str = "invalid session.create or missing consent";
        let first = timeout(INTRODUCES_WITHIN, hear()).await.ok().flatten();
        let asked = first.and_then(introduction).ok_or(INVALID)?;
        let standing = who(&asked)?;
        let (out, mut told) = unbounded_channel();
        let opened = Session::open(asked, standing, &self.shared, out);
        let (session, wishes) = opened.map_err(|_| INVALID)?;
        let session = Rc::new(session);
        self.sessions.borrow_mut().push(session.clone());
        let listen = async {
            while let Some(message) = hear().await {
                match message {
                    Message::Text(text) => session.read(&text),
                    Message::Media(media) => session.take(&media),
                }
            }
        };
        let speak = async {
            while let Some(message) = told.recv().await {
                tell(message).await;
            }
        };
        let _ = unless(listen, join(speak, session.work(wishes))).await;
        self.sessions.borrow_mut().retain(|other| !Rc::ptr_eq(other, &session));
        session.close().await;
        Ok(())
    }
}

/// The handshake. A page in a browser names where it is from, and none gets
/// in.
async fn greet(stream: TcpStream) -> Result<(Socket, String), Error> {
    let mut path = String::new();
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_MESSAGE));
    let look = |request: &Request, response: Response| {
        path = request.uri().path().to_owned();
        match request.headers().contains_key(ORIGIN) {
            true => {
                let mut refusal = ErrorResponse::default();
                *refusal.status_mut() = StatusCode::FORBIDDEN;
                Err(refusal)
            }
            false => Ok(response),
        }
    };
    let socket = accept_hdr_async_with_config(stream, look, Some(config)).await?;
    Ok((socket, path))
}

fn introduction(message: Message) -> Option<SessionCreate> {
    let Message::Text(text) = message else {
        return None;
    };
    match Incoming::parse(&text).ok()?.event {
        ClientEvent::SessionCreate(asked) => Some(asked),
        _ => None,
    }
}
