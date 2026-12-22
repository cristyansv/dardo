//! `freefall serve`: a brain for a front end of your own, over a WebSocket.

use std::io::{self, ErrorKind};
use std::net::Ipv4Addr;
use std::rc::Rc;

use freefall_kernel::config::Env;
use freefall_protocol::SESSION_PATH;
use tokio::net::TcpListener;

use crate::args::Serve;
use crate::{Failure, runtime, start, tell};

pub fn run(args: Serve, env: Env) -> Result<(), Failure> {
    let (config, notes) = args.settings.settle(env)?;
    for note in notes {
        tell(format!("note: {note}"));
    }
    let served = runtime::run(async {
        // Nobody outside this computer gets in.
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, args.port)).await?;
        tell(format!(
            "brain listening on ws://{}{SESSION_PATH} (provider={} decider={})",
            door.local_addr()?,
            config.provider,
            config.decider
        ));
        start(Rc::new(config))?.serve(door).await
    })?;
    match served {
        Some(Err(why)) => Err(no_door(&why, args.port)),
        // Somebody ended it.
        None => Ok(()),
    }
}

fn no_door(error: &io::Error, port: u16) -> Failure {
    Failure::Usage(match error.kind() {
        ErrorKind::AddrInUse => {
            let look = match cfg!(windows) {
                true => format!("netstat -ano | findstr :{port}"),
                false => format!("lsof -i :{port}"),
            };
            format!("port {port} is already in use. Another brain may be running (check with: {look}), or pass --port.")
        }
        _ => format!("cannot listen on port {port}: {error}"),
    })
}
