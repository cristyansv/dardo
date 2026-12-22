//! Whoever watches, and how it ends for them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::mpsc::UnboundedSender;

use crate::seen::Seen;

#[derive(Debug, PartialEq)]
pub(crate) enum End {
    /// Nobody looks any more.
    Unwatched,
    Lost {
        why: String,
        again: bool,
    },
}

impl End {
    pub fn lost(why: impl Into<String>, again: bool) -> End {
        End::Lost { why: why.into(), again }
    }
}

#[derive(Clone)]
pub(crate) struct Audience {
    pub seen: UnboundedSender<Seen>,
    /// Set by whoever has seen enough. Nothing is told after that, not even
    /// what is on its way.
    pub is_gone: Arc<AtomicBool>,
}

impl Audience {
    pub fn tell(&self, seen: Seen) -> Result<(), End> {
        let hears = !self.is_gone.load(Ordering::Acquire) && self.seen.send(seen).is_ok();
        hears.then_some(()).ok_or(End::Unwatched)
    }

    /// The last that is told.
    pub fn end(&self, end: End) {
        if let End::Lost { why, again } = end {
            let _ = self.tell(Seen::Lost { why, again });
        }
    }
}
