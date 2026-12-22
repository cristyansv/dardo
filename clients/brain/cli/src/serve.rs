//! `freefall serve`: the brain the app talks to.

use std::io::{self, ErrorKind};
use std::rc::Rc;

use freefall_kernel::config::Env;
use freefall_kernel::egress::keep_unnamed_local;
use freefall_kernel::job::unless;
use freefall_kernel::keyless::leave_out;
use freefall_protocol::owner::TOKEN_ENV;
use tokio::net::TcpListener;

use crate::args::Serve;
use crate::{Failure, runtime, start, tell};

/// Set by an app that keeps the brain's standard input open while it runs. A
/// brain must not outlive it: it holds the keys the app had then.
const WITH_APP: &str = "FREEFALL_EXIT_WITH_APP";

pub fn run(args: Serve, env: Env) -> Result<(), Failure> {
    let with_app = env.get(WITH_APP) == Some("1");
    let owner_token = env.get(TOKEN_ENV).map(str::to_owned);
    let mut config = args.settings.load(env)?;
    if args.only_named_hosted {
        let why = "this brain sends data only to hosted services you named";
        let kept = keep_unnamed_local(&mut config, why, "Settings > Voice, or --stt");
        config.kept_local.extend(kept);
    }
    let missing = leave_out(&mut config);
    for note in config.kept_local.iter().chain(&config.provider_note).chain(&missing) {
        tell(format!("note: {note}"));
    }
    let (host, port) = (args.host, args.port);
    let served = runtime::run(async {
        let door = TcpListener::bind((&host[..], port)).await?;
        let port = door.local_addr()?.port();
        tell(format!(
            "brain listening on ws://{host}:{port}/v1/session (provider={} decider={})",
            config.provider, config.decider
        ));
        let brain = start(Rc::new(config), owner_token)?;
        let serving = async {
            match brain.serve(door).await {
                Ok(never) => match never {},
                Err(why) => why,
            }
        };
        match with_app {
            true => unless(runtime::input_closed(), serving).await.map_or(Ok(()), Err),
            false => Err(serving.await),
        }
    })?;
    served.unwrap_or(Ok(())).map_err(|e| no_door(&e, &host, port))
}

fn no_door(error: &io::Error, host: &str, port: u16) -> Failure {
    match error.kind() {
        ErrorKind::AddrInUse => {
            let look = match cfg!(windows) {
                true => format!("netstat -ano | findstr :{port}"),
                false => format!("lsof -i :{port}"),
            };
            Failure::Usage(format!(
                "port {port} is already in use. Another brain may be running (check with: {look}), or pass --port."
            ))
        }
        _ => Failure::Usage(format!("cannot listen on {host}:{port}: {error}")),
    }
}
