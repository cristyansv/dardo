//! The apps that are connected, each over its own WebSocket.

use std::cell::RefCell;
use std::convert::Infallible;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::job::unless;
use freefall_protocol::SESSION_PATH;
use freefall_protocol::brain::{ClientEvent, Incoming, SessionCreate};
use futures_util::future::join;
use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::http::header::ORIGIN;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{WebSocketStream, accept_hdr_async_with_config};

use crate::doors::keep_open;
use crate::owner::Owner;
use crate::session::{Session, Shared, Wish};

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
        let Ok((mut socket, path)) = greet(stream).await else {
            return;
        };
        let served = match path == SESSION_PATH {
            true => self.attend(&mut socket).await,
            false => Err("expected /v1/session"),
        };
        let goodbye = served.err().map(|why| CloseFrame {
            code: CloseCode::Policy,
            reason: why.into(),
        });
        let _ = socket.close(goodbye).await;
    }

    /// The error says why the app gets no session.
    async fn attend(&self, socket: &mut Socket) -> Result<(), &'static str> {
        const INVALID: &str = "invalid session.create or missing consent";
        let asked = timeout(INTRODUCES_WITHIN, introduction(socket)).await;
        let asked = asked.ok().flatten().ok_or(INVALID)?;
        let proof = self.owner.as_ref().and_then(|owner| owner.recognize(&asked));
        if self.owner.is_some() && proof.is_none() {
            return Err("this brain serves only the app that started it");
        }
        let (out, told) = unbounded_channel();
        let opened = Session::open(asked, proof, &self.shared, out);
        let (session, wishes) = opened.map_err(|_| INVALID)?;
        let session = Rc::new(session);
        self.sessions.borrow_mut().push(session.clone());
        converse(socket, &session, told, wishes).await;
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

async fn introduction(socket: &mut Socket) -> Option<SessionCreate> {
    let Ok(Message::Text(text)) = socket.next().await? else {
        return None;
    };
    match Incoming::parse(&text).ok()?.event {
        ClientEvent::SessionCreate(asked) => Some(asked),
        _ => None,
    }
}

/// Until the app leaves.
async fn converse(
    socket: &mut Socket,
    session: &Session,
    mut told: UnboundedReceiver<String>,
    wishes: UnboundedReceiver<Wish>,
) {
    let (mut sink, mut stream) = socket.split();
    let listen = async {
        while let Some(Ok(message)) = stream.next().await {
            match message {
                Message::Text(text) => session.read(&text),
                Message::Binary(media) => session.take(&media),
                _ => {}
            }
        }
    };
    let speak = async {
        while let Some(text) = told.recv().await {
            // Listening ends as well when the app is gone.
            let _ = sink.send(text.into()).await;
        }
    };
    let _ = unless(listen, join(speak, session.work(wishes))).await;
}
