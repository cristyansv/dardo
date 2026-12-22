//! What it needs of the Mac.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime};

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use tokio::time::sleep;

use crate::signer::Signer;
use crate::tool::run;

const CODESIGN: &str = "/usr/bin/codesign";

pub trait Mac: Send + Sync {
    /// Says how long it was, on a clock that goes on while the Mac sleeps.
    fn wait(&self, time: Duration) -> LocalBoxFuture<'static, Duration>;

    /// `None`: nobody can prove that they made this app.
    fn signer(&self, app: &Path) -> Option<Signer>;

    /// Whether all of the app is as that signer left it. An error is what is
    /// wrong.
    fn verify(&self, app: &Path, signer: &Signer) -> Result<(), String>;
}

pub struct ThisMac;

impl Mac for ThisMac {
    fn wait(&self, time: Duration) -> LocalBoxFuture<'static, Duration> {
        let wait = async move {
            let start = SystemTime::now();
            sleep(time).await;
            // The user can put that clock back.
            start.elapsed().unwrap_or(time)
        };
        wait.boxed_local()
    }

    fn signer(&self, app: &Path) -> Option<Signer> {
        let said = run(Command::new(CODESIGN).args(["-d", "-r-"]).arg(app));
        Signer::read(&said.ok()?)
    }

    fn verify(&self, app: &Path, signer: &Signer) -> Result<(), String> {
        let wanted = format!("-R={}", signer.requirement());
        run(Command::new(CODESIGN)
            .args(["--verify", "--deep", "--strict", &wanted])
            .arg(app))
        .map(drop)
    }
}
