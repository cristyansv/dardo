//! What the brain sees of the screen: the pictures, and in the only app it
//! works in the elements that are on them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use freefall_eyes::{Hold, Shot, search, table, under};
use freefall_kernel::job::off_thread;
use freefall_kernel::wire::Wire;
use freefall_protocol::brain::AxElement;
use freefall_protocol::ev;
use freefall_system::{Desk, Mapping, Point, Process};
use tokio::sync::watch;

use super::frames::Frames;
use super::tables::Tables;

pub struct Screen {
    wire: Rc<Wire>,
    desk: Arc<dyn Desk>,
    pub frames: RefCell<Frames>,
    pub tables: RefCell<Tables>,
    /// The process of the only app, once its windows are in the pictures.
    pub shared: Cell<Option<Process>>,
    /// Why no picture leaves.
    pub hides: Cell<Option<Hold>>,
    newest: watch::Sender<Option<(u32, Mapping)>>,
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
        self.newest.send_replace(Some((number, shot.mapping)));
    }

    /// Lists the elements of the only app for each picture. When that takes
    /// longer than until the next one, some have no list.
    pub async fn list(&self) {
        let mut newest = self.newest.subscribe();
        // The first one may be there already.
        newest.mark_changed();
        while newest.changed().await.is_ok() {
            let picture = *newest.borrow_and_update();
            let Some(((number, picture), app)) = picture.zip(self.shared.get()) else {
                continue;
            };
            let app = self.desk.elements(app.pid);
            let table = off_thread(move || table(&app, picture)).await;
            if self.hides.get().is_none() {
                let news = self.tables.borrow_mut().add(table, picture, number);
                self.wire.tell(ev::AX_ELEMENTS, &news);
            }
        }
    }

    /// Everything accessibility lists of an app now, if the brain may see it.
    pub async fn search(&self, app: i32) -> Vec<AxElement> {
        let picture = self.frames.borrow().mapping(None);
        let Some(picture) = picture.filter(|_| self.hides.get().is_none()) else {
            return vec![];
        };
        let app = self.desk.elements(app);
        off_thread(move || search(&app, picture)).await
    }

    /// What a click there would press, if the brain may see it.
    pub async fn under(&self, app: i32, place: Point, picture: Mapping) -> Option<AxElement> {
        let app = self.desk.elements(app);
        let found = off_thread(move || under(&app, place, picture)).await;
        found.filter(|_| self.hides.get().is_none())
    }
}
