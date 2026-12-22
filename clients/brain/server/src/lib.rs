//! The brain's sessions: an app connects over a local WebSocket, shows its
//! screen, hands on what the user types and says, and runs the lines that
//! come back. One thing acts at a time, whoever asked for it.

mod apps;
mod control;
mod doors;
mod owner;
mod services;
mod session;
#[cfg(test)]
mod tests;

use std::io::{self, Write, stderr};
use std::rc::Rc;

use freefall_kernel::job::unless;
use tokio::net::TcpListener;

use self::apps::Apps;
use self::control::Door;
pub use self::control::ask;
use self::owner::Owner;
pub use self::services::{Call, Services};
pub use self::session::Shared;

/// Serve the apps that connect to `door`, and the user's other programs, until
/// this is dropped. `owner_token`: from the app that started this brain, which
/// is then the only one it serves.
pub async fn serve(door: TcpListener, shared: Shared, owner_token: Option<String>) -> io::Result<()> {
    let home = shared.config.env.home();
    let control = Door::open(&home, door.local_addr()?.port()).await?;
    let apps = Rc::new(Apps::new(shared, owner_token.and_then(Owner::new)));
    match unless(control::serve(apps.clone(), control), apps.welcome(door)).await {
        Ok(never) | Err(never) => match never {},
    }
}

/// One line for whoever started the brain. The app keeps them as its log.
fn log(line: &str) {
    // An app that is gone reads nothing any more.
    let _ = writeln!(stderr(), "{line}");
}
