//! The client's side of the owner proof (`freefall_protocol::owner`): the
//! token its launcher gave it, and who listens at a brain's address.

use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use freefall_protocol::owner::MIN_TOKEN;
pub use freefall_protocol::owner::{Role, TOKEN_ENV, matches, proof, random_hex};
use tungstenite::Message;
use tungstenite::protocol::frame::coding::CloseCode;

/// The brain URL the launcher started that brain on: the token only proves
/// a brain at this address.
pub const BRAIN_ENV: &str = "FREEFALL_OWNER_BRAIN";

/// The token the launcher gave this client for `brain`, from the
/// environment. None when it started no brain, or started it elsewhere.
pub fn from_env(brain: &str) -> Option<String> {
    let token = std::env::var(TOKEN_ENV).ok().filter(|t| t.len() >= MIN_TOKEN)?;
    let url = std::env::var(BRAIN_ENV).ok()?;
    (url == brain).then_some(token)
}

/// What listens at a brain address.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Listener {
    Nothing,
    /// A Freefall brain: it upgrades `/v1/freefall-probe` and closes it with
    /// 1008 before any session exists (`server/__init__.py` `websocket`).
    /// No session, key or frame is involved.
    Freefall,
    /// Any other program (another app holding the port).
    Other,
}

/// Probe `addr`: the connect within `timeout`, then the handshake and the
/// close within `timeout` more, however much the program there sends.
pub fn listener(addr: SocketAddr, timeout: Duration) -> Listener {
    let Ok(stream) = TcpStream::connect_timeout(&addr, timeout) else {
        return Listener::Nothing;
    };
    let deadline = Instant::now() + timeout;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let url = format!("ws://{addr}/v1/freefall-probe");
    let Ok((mut ws, _)) = tungstenite::client::client(url.as_str(), stream) else {
        return Listener::Other;
    };
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || ws.get_ref().set_read_timeout(Some(left)).is_err() {
            return Listener::Other;
        }
        match ws.read() {
            Ok(Message::Close(Some(frame))) if frame.code == CloseCode::Policy => return Listener::Freefall,
            Ok(Message::Close(_)) | Err(_) => return Listener::Other,
            Ok(_) => {}
        }
    }
}

/// Where this launch's brain goes, for the address the client was given.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// Start our brain here. `moved`: the asked port was held by another
    /// program, and this note says so.
    Start { addr: SocketAddr, moved: Option<String> },
    /// A Freefall brain someone else runs answers at the asked address: use
    /// it, unverified.
    Use(SocketAddr),
}

/// The ports tried after the asked one, as the Mac app (8766 to 8775 for 8765).
pub const MORE_PORTS: u16 = 10;

/// Pick the place for `asked` with `probe` (`listener` outside tests).
pub fn place(asked: SocketAddr, probe: &dyn Fn(SocketAddr) -> Listener) -> Result<Place, String> {
    match probe(asked) {
        Listener::Nothing => {
            return Ok(Place::Start {
                addr: asked,
                moved: None,
            });
        }
        Listener::Freefall => return Ok(Place::Use(asked)),
        Listener::Other => {}
    }
    let last = asked.port().saturating_add(MORE_PORTS);
    for port in asked.port().saturating_add(1)..=last {
        let addr = SocketAddr::new(asked.ip(), port);
        if probe(addr) == Listener::Nothing {
            let moved = format!(
                "Port {} is used by another program (not a Freefall brain), so Freefall's brain listens on {port} this time.",
                asked.port()
            );
            return Ok(Place::Start {
                addr,
                moved: Some(moved),
            });
        }
    }
    let p = asked.port();
    let which = if cfg!(windows) {
        format!("netstat -ano | findstr :{p}")
    } else {
        format!("ss -ltnp | grep :{p}")
    };
    Err(format!(
        "Port {p} is used by another program (not a Freefall brain), and so are ports {} to {last}. \
         Close the program using port {p} (see which one with: {which}), then start Freefall again.",
        p.saturating_add(1)
    ))
}

/// The brain URL for `addr`.
pub fn url(addr: SocketAddr) -> String {
    format!("ws://{addr}{}", crate::protocol::SESSION_PATH)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(port: u16) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], port))
    }

    #[test]
    fn another_program_on_the_port_moves_our_brain_to_the_next_free_one() {
        let free = |a: SocketAddr| {
            if a.port() == 8765 {
                Listener::Nothing
            } else {
                Listener::Other
            }
        };
        assert_eq!(
            place(addr(8765), &free),
            Ok(Place::Start {
                addr: addr(8765),
                moved: None
            })
        );
        let freefall = |_: SocketAddr| Listener::Freefall;
        assert_eq!(place(addr(8765), &freefall), Ok(Place::Use(addr(8765))));
        // 8765 is another program, 8766 a Freefall brain we cannot prove: skip both.
        let busy = |a: SocketAddr| match a.port() {
            8765 => Listener::Other,
            8766 => Listener::Freefall,
            _ => Listener::Nothing,
        };
        match place(addr(8765), &busy).unwrap() {
            Place::Start {
                addr: a,
                moved: Some(note),
            } => {
                assert_eq!(a, addr(8767));
                assert!(
                    note.contains("Port 8765 is used by another program") && note.contains("8767"),
                    "{note}"
                );
            }
            other => panic!("{other:?}"),
        }
        let full = |_: SocketAddr| Listener::Other;
        let err = place(addr(8765), &full).unwrap_err();
        assert!(err.contains("8766 to 8775"), "{err}");
        assert_eq!(url(addr(8767)), "ws://127.0.0.1:8767/v1/session");
    }

    #[test]
    fn the_probe_tells_a_freefall_brain_from_another_program_and_an_empty_port() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let wait = Duration::from_secs(2);
        let empty = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert_eq!(listener(empty, wait), Listener::Nothing);

        // A program that answers HTTP but is no WebSocket brain.
        let other = TcpListener::bind("127.0.0.1:0").unwrap();
        let other_addr = other.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let (mut s, _) = other.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n");
        });
        assert_eq!(listener(other_addr, wait), Listener::Other);
        t.join().unwrap();

        // A brain: upgrades the probe, then closes it with 1008.
        let brain = TcpListener::bind("127.0.0.1:0").unwrap();
        let brain_addr = brain.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let (s, _) = brain.accept().unwrap();
            let mut ws = tungstenite::accept(s).unwrap();
            let frame = tungstenite::protocol::CloseFrame {
                code: CloseCode::Policy,
                reason: "expected /v1/session".into(),
            };
            let _ = ws.close(Some(frame));
            let _ = ws.read();
        });
        assert_eq!(listener(brain_addr, wait), Listener::Freefall);
        t.join().unwrap();
    }
}
