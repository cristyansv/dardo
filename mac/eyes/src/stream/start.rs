//! Whether a stream runs. macOS can leave everybody who starts one without an
//! answer for minutes, and brings the pictures all the while.

use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::time::Duration;

use crate::camera::Refused;

/// For whatever comes first: the answer of the system, or a picture.
#[derive(Clone)]
pub(super) struct Starts(SyncSender<Result<(), Refused>>);

/// There for as long as somebody wants the stream.
pub(super) struct Wanted(Receiver<Result<(), Refused>>);

pub(super) fn start() -> (Starts, Wanted) {
    let (told, answer) = sync_channel(1);
    (Starts(told), Wanted(answer))
}

impl Starts {
    /// So it runs.
    pub fn brings_a_picture(&self) {
        let _ = self.0.try_send(Ok(()));
    }

    /// The system has answered. Whether it runs now, and nobody wants it any
    /// more: it could not be stopped before.
    pub fn is_answered(&self, answer: Result<(), Refused>) -> bool {
        matches!(self.0.try_send(answer), Err(TrySendError::Disconnected(Ok(()))))
    }
}

impl Wanted {
    pub fn wait(&self, patience: Duration) -> Result<(), Refused> {
        self.0.recv_timeout(patience).unwrap_or(Err(Refused::Failed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_runs_once_the_system_says_so_or_brings_a_picture() {
        let (starts, wanted) = start();
        assert_eq!(wanted.wait(Duration::ZERO), Err(Refused::Failed));
        starts.brings_a_picture();
        starts.brings_a_picture();
        assert_eq!(wanted.wait(Duration::ZERO), Ok(()));

        let (starts, wanted) = start();
        assert!(!starts.is_answered(Err(Refused::NotAllowed)));
        assert_eq!(wanted.wait(Duration::ZERO), Err(Refused::NotAllowed));

        let (starts, wanted) = start();
        assert!(!starts.is_answered(Ok(())), "whoever wants it stops it");
        assert_eq!(wanted.wait(Duration::ZERO), Ok(()));
    }

    #[test]
    fn one_that_nobody_wants_any_more_is_stopped_once_it_has_started() {
        let answered_late = |answer| {
            let (starts, wanted) = start();
            starts.brings_a_picture();
            drop(wanted);
            starts.is_answered(answer)
        };
        assert!(answered_late(Ok(())));
        assert!(!answered_late(Err(Refused::Failed)), "there is nothing to stop");
    }
}
