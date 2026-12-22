//! The brain, in this program: it thinks on a thread of its own, and what
//! both say to each other never leaves the process.

use std::io;
use std::rc::Rc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use freefall_kernel::Config;
use freefall_kernel::connection::{Connection, Message};
use freefall_kernel::wire::Wire;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::timeout;

/// How long the session has to let go of what it holds when somebody ends
/// the program.
const LET_GO: Duration = Duration::from_millis(300);
/// As of any program that Ctrl+C ends.
const ENDED: i32 = 130;

pub struct Link {
    // In this order: the end of the wire ends the brain, and only then can
    // its thread be waited for.
    pub wire: Wire,
    heard: UnboundedReceiver<Message>,
    waiting: Runtime,
    brain: Thread,
}

/// The brain says nothing any more.
#[derive(Debug, PartialEq)]
pub struct Over;

impl Link {
    pub fn start(config: Config) -> io::Result<Link> {
        let (ours, its) = Connection::pair();
        let brain = thread::Builder::new()
            .name("brain".into())
            .spawn(move || think(config, its))?;
        Link::over(ours, Thread(Some(brain)))
    }

    /// To a brain that somebody else runs.
    #[cfg(any(test, feature = "testing"))]
    pub fn to(brain: Connection) -> io::Result<Link> {
        Link::over(brain, Thread(None))
    }

    fn over(Connection { heard, told }: Connection, brain: Thread) -> io::Result<Link> {
        Ok(Link {
            wire: Wire::new(told),
            heard,
            waiting: Builder::new_current_thread().enable_time().build()?,
            brain,
        })
    }

    /// The next thing the brain says, if it says something in that time.
    pub fn hear(&mut self, within: Duration) -> Result<Option<String>, Over> {
        let heard = &mut self.heard;
        match self.waiting.block_on(async { timeout(within, heard.recv()).await }) {
            Ok(Some(Message::Text(text))) => Ok(Some(text)),
            // A voice, which nobody plays here.
            Ok(Some(Message::Media(_))) | Err(_) => Ok(None),
            Ok(None) => Err(Over),
        }
    }

    /// Why it says nothing any more.
    pub fn why_over(&mut self) -> String {
        self.brain.join().unwrap_or("the brain is gone".into())
    }
}

/// The one the brain runs on.
struct Thread(Option<JoinHandle<Result<(), String>>>);

impl Thread {
    /// Waits for its end. What it said, if it ended by itself.
    fn join(&mut self) -> Option<String> {
        match self.0.take()?.join() {
            Ok(ended) => ended.err(),
            Err(_) => Some("the brain stopped because of a mistake in it".into()),
        }
    }
}

impl Drop for Thread {
    fn drop(&mut self) {
        self.join();
    }
}

fn think(config: Config, app: Connection) -> Result<(), String> {
    let work = async {
        let brain = freefall::start(Rc::new(config), None).map_err(|why| why.to_string())?;
        brain.attend(app).await.map_err(String::from)
    };
    match freefall::runtime::run(work) {
        Ok(Some(ended)) => ended,
        Ok(None) => {
            thread::sleep(LET_GO);
            freefall::leave(ENDED)
        }
        Err(why) => Err(why.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use freefall_protocol::brain::Empty;
    use freefall_protocol::ev;

    use super::*;
    use crate::testing::quiet;

    #[test]
    fn it_carries_what_both_say() {
        let (ours, mut its) = Connection::pair();
        let mut link = Link::to(ours).unwrap();
        link.wire.tell(ev::LIVE_STOP, &Empty {});
        let Ok(Message::Text(heard)) = its.heard.try_recv() else {
            panic!("nothing was said")
        };
        assert!(heard.contains(ev::LIVE_STOP));

        assert_eq!(link.hear(Duration::ZERO), Ok(None));
        its.told.send(Message::Media(vec![0; 16])).unwrap();
        its.told.send(Message::Text("hello".into())).unwrap();
        assert_eq!(link.hear(Duration::ZERO), Ok(None), "a voice");
        assert_eq!(link.hear(Duration::ZERO), Ok(Some("hello".into())));
        drop(its);
        assert_eq!(link.hear(Duration::from_secs(9)), Err(Over));
        assert_eq!(link.why_over(), "the brain is gone");
    }

    #[test]
    fn waiting_takes_no_longer_than_it_may() {
        let (ours, _its) = Connection::pair();
        let mut link = Link::to(ours).unwrap();
        let began = Instant::now();
        assert_eq!(link.hear(Duration::from_millis(20)), Ok(None));
        assert!((20..500).contains(&began.elapsed().as_millis()));
    }

    #[test]
    fn a_brain_that_ends_says_why() {
        let home = tempfile::tempdir().unwrap();
        let mut link = Link::start(quiet(home.path())).unwrap();
        // It expects to be told first what kind of a session this is.
        link.wire.tell(ev::LIVE_STOP, &Empty {});
        let ended = loop {
            if link.hear(Duration::from_secs(20)).is_err() {
                break link.why_over();
            }
        };
        assert!(ended.contains("session.create"), "{ended}");
    }
}
