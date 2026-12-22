//! What the brain sees of the screen: the pictures, and in the only app it
//! works in the elements that are on them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use freefall_eyes::{Hold, Scope, Shot, search, table, under};
use freefall_kernel::job::off_thread;
use freefall_kernel::wire::Wire;
use freefall_protocol::brain::AxElement;
use freefall_protocol::ev;
use freefall_system::{Desk, Mapping, Point, Process};
use tokio::sync::watch;
use tokio::time::{Instant, timeout_at};

use super::frames::Frames;
use super::tables::Tables;

/// From one list to the next while pictures keep coming: an app that moves
/// has enough to do without being asked for all it shows.
const PAUSE: Duration = Duration::from_millis(250);
/// After this without a newer one, a picture shows how things stay.
const RESTS: Duration = Duration::from_millis(50);

pub struct Screen {
    wire: Rc<Wire>,
    desk: Arc<dyn Desk>,
    pub frames: RefCell<Frames>,
    pub tables: RefCell<Tables>,
    /// The process of the only app, once its windows are in the pictures.
    pub shared: Cell<Option<Process>>,
    /// Why no picture leaves.
    pub hides: Cell<Option<Hold>>,
    newest: watch::Sender<Option<Shown>>,
}

#[derive(Clone, Copy)]
struct Shown {
    number: u32,
    picture: Mapping,
    at: Instant,
}

impl Screen {
    pub fn new(wire: Rc<Wire>, desk: Arc<dyn Desk>) -> Screen {
        Screen {
            wire,
            desk,
            frames: RefCell::default(),
            tables: RefCell::default(),
            shared: Cell::default(),
            hides: Cell::default(),
            newest: watch::Sender::new(None),
        }
    }

    /// What is typed now is for nobody to see.
    pub fn hides_typing(&self) -> bool {
        self.hides.get().is_some() || self.desk.types_in_secret()
    }

    pub fn show(&self, shot: &Shot) {
        let (number, details) = self.frames.borrow_mut().add(shot, self.wire.clock);
        // The brain finds the picture by its number, so that comes first.
        self.wire.show(number, &shot.jpeg);
        self.wire.tell(ev::FRAME_META, &details);
        self.newest.send_replace(Some(Shown {
            number,
            picture: shot.mapping,
            at: Instant::now(),
        }));
    }

    /// Lists the elements of the only app for each picture. Those that a newer
    /// one follows soon have no list.
    pub async fn list(&self) {
        let mut newest = self.newest.subscribe();
        // The first one may be there already.
        newest.mark_changed();
        let mut opens = Instant::now();
        while newest.changed().await.is_ok() {
            let shown = rested(&mut newest, opens).await;
            opens = Instant::now() + PAUSE;
            let Some((Shown { number, picture, .. }, app)) = shown.zip(self.shared.get()) else {
                continue;
            };
            let desk = self.desk.clone();
            let table = off_thread(move || table(&*desk, app.pid, picture)).await;
            if self.hides.get().is_none() {
                let news = self.tables.borrow_mut().add(table, picture, number);
                self.wire.tell(ev::AX_ELEMENTS, &news);
            }
        }
    }

    /// Everything accessibility lists there now, if the brain may see it.
    pub async fn search(&self, scope: Scope) -> Vec<AxElement> {
        let picture = self.frames.borrow().mapping(None);
        let Some(picture) = picture.filter(|_| self.hides.get().is_none()) else {
            return vec![];
        };
        let desk = self.desk.clone();
        let found = off_thread(move || search(&*desk, scope, picture)).await;
        match self.hides.get() {
            None => found,
            Some(_) => vec![],
        }
    }

    /// What a click there would press, if the brain may see it.
    pub async fn under(&self, scope: Scope, place: Point, picture: Mapping) -> Option<AxElement> {
        let desk = self.desk.clone();
        let found = off_thread(move || under(&*desk, scope, place, picture)).await;
        found.filter(|_| self.hides.get().is_none())
    }
}

/// The newest picture as soon as no other follows, and at the latest then.
async fn rested(newest: &mut watch::Receiver<Option<Shown>>, latest: Instant) -> Option<Shown> {
    loop {
        let shown = *newest.borrow_and_update();
        let rests = shown.map_or(latest, |shown| latest.min(shown.at + RESTS));
        let Ok(Ok(())) = timeout_at(rests, newest.changed()).await else {
            return shown;
        };
    }
}

#[cfg(test)]
mod tests {
    use freefall_kernel::connection::Message;
    use freefall_protocol::brain::{ClientEvent, Incoming};
    use freefall_system::Rect;
    use freefall_system::testing::{FakeDesk, FakeElement};
    use futures_util::future::join3;
    use tokio::sync::mpsc::unbounded_channel;
    use tokio::time::{sleep_until, timeout};

    use super::*;

    const EDITOR: i32 = 10;

    /// Pictures come at these times, numbered from 1. When which of them got a
    /// list.
    async fn lists(times: impl IntoIterator<Item = u64>) -> Vec<(u128, u64)> {
        let desk = Arc::new(FakeDesk::new());
        desk.describe(EDITOR, FakeElement::new("AXApplication").of(EDITOR));
        let (told, mut heard) = unbounded_channel();
        let screen = Screen::new(Rc::new(Wire::new(told)), desk);
        screen.shared.set(Some(Process {
            pid: EDITOR,
            started: 1,
        }));
        let shot = Shot {
            jpeg: vec![],
            mapping: Mapping {
                width: 200,
                height: 100,
                display: 1,
                area: Rect::new(0.0, 0.0, 400.0, 200.0),
            },
            windows: None,
            changed: Some([0, 0, 200, 100]),
            captured: std::time::Instant::now(),
        };
        let start = Instant::now();
        let shows = async {
            for time in times {
                sleep_until(start + Duration::from_millis(time)).await;
                screen.show(&shot);
            }
        };
        let mut lists = Vec::new();
        let hears = async {
            while let Some(message) = heard.recv().await {
                let Message::Text(text) = message else { continue };
                if let ClientEvent::AxElements(list) = Incoming::parse(&text).unwrap().event {
                    lists.push((start.elapsed().as_millis(), list.frame_seq));
                }
            }
        };
        let all = join3(shows, screen.list(), hears);
        assert!(timeout(Duration::from_secs(60), all).await.is_err(), "it goes on");
        lists
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_moves_is_listed_now_and_then_and_right_away_once_it_rests() {
        let thirty_a_second = (0..24).map(|n| n * 33);
        let expected = [(0, 1), (250, 8), (500, 16), (750, 23), (809, 24)];
        assert_eq!(lists(thirty_a_second).await, expected);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_picture_that_comes_alone_is_listed_at_once() {
        assert_eq!(lists([0, 300, 1300]).await, [(0, 1), (300, 2), (1300, 3)]);
    }
}
