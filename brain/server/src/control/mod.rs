//! Requests of the user's other programs (`freefall mcp`) to the session of
//! the app: one JSON line each, answered with one.

#[cfg(any(windows, test))]
mod loopback;
#[cfg(unix)]
mod unix;

use std::convert::Infallible;
use std::fs;
use std::io;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::time::timeout;

#[cfg(windows)]
use self::loopback as system;
#[cfg(unix)]
use self::unix as system;
use crate::apps::Apps;
use crate::doors::keep_open;
use crate::secret::matches;

/// Of the user, for what programs of theirs share.
const FOLDER: &str = ".freefall";
const REQUEST_WITHIN: Duration = Duration::from_secs(5);
/// Of a request, in bytes.
const MAX_REQUEST: u64 = 256 << 10;
const UNAUTHORIZED: &str = "unauthorized";

pub use self::system::Door;

/// Answer whoever comes to the door.
pub async fn serve(apps: Rc<Apps>, door: Door) -> Infallible {
    let attend = |stream| {
        let (apps, token) = (apps.clone(), door.token().map(str::to_owned));
        async move { attend(&apps, stream, token.as_deref()).await }
    };
    keep_open(async || door.next().await, attend).await
}

/// Where brains of this user answer, or did.
pub fn ports(home: &Path) -> Vec<u16> {
    let names = fs::read_dir(home.join(FOLDER)).into_iter().flatten().flatten();
    let port = |name: &str| name.strip_prefix("control-")?.split_once('.')?.0.parse().ok();
    names.filter_map(|file| port(file.file_name().to_str()?)).collect()
}

/// Where they answer now.
pub async fn answering(home: &Path) -> Vec<u16> {
    let mut found = vec![];
    for port in ports(home) {
        if system::knock(home, port).await.is_some() {
            found.push(port);
        }
    }
    found.sort_unstable();
    found
}

/// Ask the brain on `port`. `None`: there is none, or no app is connected to
/// it.
pub async fn ask(home: &Path, port: u16, request: Value) -> Result<Option<Value>, String> {
    let Some((stream, token)) = system::knock(home, port).await else {
        return Ok(None);
    };
    let answer = exchange(stream, request, token).await;
    let mut answer = answer.map_err(|e| format!("the brain did not answer: {e}"))?;
    match answer["error"].as_str() {
        // An endpoint that an older brain left behind.
        Some(UNAUTHORIZED) => Ok(None),
        Some(why) => Err(why.into()),
        None => Ok(answer.get_mut("value").map(Value::take)),
    }
}

async fn exchange(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    mut request: Value,
    token: Option<String>,
) -> io::Result<Value> {
    if let Some(token) = token {
        request["token"] = token.into();
    }
    let mut stream = BufReader::new(stream);
    stream.write_all(format!("{request}\n").as_bytes()).await?;
    let mut answer = String::new();
    stream.read_line(&mut answer).await?;
    Ok(serde_json::from_str(&answer)?)
}

/// `token`: what a request has to show when anybody on this computer can
/// reach the channel.
pub async fn attend(apps: &Apps, stream: impl AsyncRead + AsyncWrite + Unpin, token: Option<&str>) {
    let mut stream = BufReader::new(stream);
    let mut line = String::new();
    let mut request = (&mut stream).take(MAX_REQUEST);
    let answer = match timeout(REQUEST_WITHIN, request.read_line(&mut line)).await {
        Ok(Ok(_)) => answer(apps, &line, token).await,
        _ => Err("no request".into()),
    };
    let answer = match answer {
        Ok(Some(value)) => json!({ "value": value }),
        Ok(None) => json!({"offline": true}),
        Err(why) => json!({ "error": why }),
    };
    // Nobody is there any more when this fails.
    let _ = stream.write_all(format!("{answer}\n").as_bytes()).await;
}

async fn answer(apps: &Apps, line: &str, token: Option<&str>) -> Result<Option<Value>, String> {
    let request: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    if let Some(token) = token {
        let shown = request["token"].as_str().unwrap_or_default();
        if !matches(shown, token) {
            return Err(UNAUTHORIZED.into());
        }
    }
    match &apps.sessions()[..] {
        [] => Ok(None),
        [session] => {
            let call = serde_json::from_value(request).map_err(|e| e.to_string())?;
            session.call(call).await.map(Some)
        }
        _ => Err("connect only one app for MCP control".into()),
    }
}
