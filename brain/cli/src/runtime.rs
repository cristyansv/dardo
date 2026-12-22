//! What the commands that wait for something run on: one thread, until their
//! work is over or somebody ends the program.

use std::io::{self, Read};
use std::thread;

use freefall_kernel::job::unless;
use tokio::runtime::{Builder, LocalOptions};
use tokio::signal;
use tokio::sync::oneshot;

/// `None`: somebody ended it. What the work left in files or other programs
/// is gone by then.
pub fn run<T>(work: impl Future<Output = T>) -> io::Result<Option<T>> {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build_local(LocalOptions::default())?;
    let done = runtime.block_on(unless(told_to_stop(), work));
    // A blocking call may go on for a while, and nobody needs it now.
    runtime.shutdown_background();
    Ok(done.ok())
}

async fn told_to_stop() {
    #[cfg(unix)]
    if let Ok(mut terminate) = signal::unix::signal(signal::unix::SignalKind::terminate()) {
        let _ = unless(terminate.recv(), signal::ctrl_c()).await;
        return;
    }
    let _ = signal::ctrl_c().await;
}

/// Until whoever holds the other end of standard input lets go of it or ends,
/// however it ends.
pub async fn input_closed() {
    let (tell, told) = oneshot::channel::<()>();
    // It cannot be told to stop reading, so it is not the runtime's thread.
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        while input.read(&mut [0; 4096]).is_ok_and(|n| n > 0) {}
        drop(tell);
    });
    let _ = told.await;
}
