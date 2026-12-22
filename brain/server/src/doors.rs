//! Taking connections.

use std::convert::Infallible;
use std::io;
use std::time::Duration;

use tokio::task::spawn_local;
use tokio::time::sleep;

/// Before the next try, when this computer has no room for a connection.
const BREATH: Duration = Duration::from_millis(100);

/// Serve whoever comes, each one by itself.
pub async fn keep_open<S, F>(mut accept: impl AsyncFnMut() -> io::Result<S>, serve: impl Fn(S) -> F) -> Infallible
where
    F: Future<Output = ()> + 'static,
{
    loop {
        match accept().await {
            Ok(stream) => {
                spawn_local(serve(stream));
            }
            Err(e) => {
                crate::log(&format!("cannot take a connection: {e}"));
                sleep(BREATH).await;
            }
        }
    }
}
