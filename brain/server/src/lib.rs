//! The brain's sessions: an app connects, shows its screen, hands on what
//! the user types and says, and runs the lines that come back. One thing acts
//! at a time, whoever asked for it.

mod apps;
mod control;
mod doors;
mod secret;
mod services;
mod session;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::convert::Infallible;
use std::io::{self, Write, stderr};
use std::rc::Rc;
use std::thread;

use freefall_kernel::Config;
use freefall_kernel::connection::Connection;
use freefall_kernel::job::unless;
use freefall_planner::Ids;
use tokio::net::TcpListener;

use self::apps::Apps;
use self::control::Door;
pub use self::control::{answering, ask, ports};
pub use self::services::{Call, Judge, LiveParts, Services};
use self::session::Shared;

/// The sessions of a user's apps. They end when it is dropped.
pub struct Brain {
    apps: Rc<Apps>,
}

impl Brain {
    /// `version`: of the program, for the apps that connect.
    pub fn new(version: &'static str, config: Rc<Config>, services: Rc<dyn Services>) -> io::Result<Brain> {
        let ids = first_task_id()?;
        // The first line of the user does not wait for it.
        thread::spawn(freefall_gate::warm);
        let shared = Shared {
            version,
            config,
            services,
            ids,
        };
        Ok(Brain {
            apps: Rc::new(Apps::new(shared)),
        })
    }

    /// Serve the apps that connect to `door`, which can make the user's
    /// settings only stricter, and the user's other programs.
    pub async fn serve(&self, door: TcpListener) -> io::Result<Infallible> {
        let others = self.open_control(door.local_addr()?.port()).await?;
        match unless(others, self.apps.clone().welcome(door)).await {
            Ok(never) | Err(never) => match never {},
        }
    }

    /// Serve the app of this same program, which sets the user's settings,
    /// until it lets go. The error says why it gets no session.
    pub async fn attend(&self, mut app: Connection) -> Result<(), &'static str> {
        let tell = async |message| {
            // It stops listening when it lets go.
            let _ = app.told.send(message);
        };
        self.apps.attend(async || app.heard.recv().await, tell, true).await
    }

    /// Let the user's other programs ask the session of the app, by the name
    /// `port`, while what this gives is awaited.
    pub async fn open_control(&self, port: u16) -> io::Result<impl Future<Output = Infallible> + use<>> {
        let door = Door::open(&self.apps.home(), port).await?;
        Ok(control::serve(self.apps.clone(), door))
    }
}

/// Another program may still hold the id of a task from before this brain
/// started, and it must not name a new one. They fit a JSON number.
fn first_task_id() -> io::Result<Ids> {
    const TASKS_OF_A_BRAIN: u64 = 100_000;
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    let brain = u64::from_le_bytes(random) >> 29;
    Ok(Rc::new(Cell::new(brain * TASKS_OF_A_BRAIN + 1)))
}

/// One line for whoever started the brain. The app keeps them as its log.
fn log(line: &str) {
    // An app that is gone reads nothing any more.
    let _ = writeln!(stderr(), "{line}");
}
