//! Waiting for the element table that matches a frame: the client reads
//! accessibility just after it sends the frame.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::Frame;
use freefall_lines::ElementTable;
use freefall_protocol::brain::AxElements;
use tokio::sync::Notify;
use tokio::time::{Instant, timeout_at};

/// How long a turn waits for the table read for its frame.
pub const TABLE_WAIT: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct ElementStore {
    latest: RefCell<Option<Rc<ElementTable>>>,
    news: Notify,
    is_expecting: bool,
}

impl ElementStore {
    /// Of a client that reads a table for every frame, so the first one comes
    /// too.
    pub fn expecting() -> ElementStore {
        ElementStore {
            is_expecting: true,
            ..ElementStore::default()
        }
    }

    /// A table from the client, or its word that the last one still holds for
    /// a newer frame.
    pub fn receive(&self, told: AxElements) -> Result<(), &'static str> {
        let [width, height] = told.frame;
        let is_same = |table: &Rc<ElementTable>| table.elements.list == told.table && table.fits(width, height);
        let mut latest = self.latest.borrow_mut();
        if told.unchanged != Some(true) {
            *latest = Some(Rc::new(ElementTable::read(told)?));
        } else if let Some(table) = latest.as_mut().filter(|table| is_same(table)) {
            let table = Rc::make_mut(table);
            table.frame_seq = table.frame_seq.max(told.frame_seq);
        }
        self.news.notify_waiters();
        Ok(())
    }

    pub fn clear(&self) {
        self.latest.take();
    }

    pub fn latest(&self) -> Option<Rc<ElementTable>> {
        self.latest.borrow().clone()
    }

    /// The newest table for a frame of this size, however old.
    pub fn sized_for(&self, frame: &Frame) -> Option<Rc<ElementTable>> {
        self.latest().filter(|table| table.fits(frame.width, frame.height))
    }

    /// The table read at or after this frame, if it is here already.
    pub fn read_for(&self, frame: &Frame) -> Option<Rc<ElementTable>> {
        self.sized_for(frame).filter(|table| table.frame_seq >= frame.seq)
    }

    /// The table for `frame`, waiting up to `limit` for one that was read at
    /// or after it. The older one when none comes: it may still be right.
    /// Nobody waits for a client that never sent a table and may have none.
    pub async fn wait_for(&self, frame: &Frame, limit: Duration) -> Option<Rc<ElementTable>> {
        let end = Instant::now() + limit;
        loop {
            let news = self.news.notified();
            let waits = match self.latest() {
                Some(table) => table.frame_seq < frame.seq,
                None => self.is_expecting,
            };
            if !waits || timeout_at(end, news).await.is_err() {
                return self.sized_for(frame);
            }
        }
    }

    /// Wait for a table other than `previous`.
    pub async fn next(&self, previous: Option<&ElementTable>) -> Rc<ElementTable> {
        loop {
            let news = self.news.notified();
            let is_new = |table: &Rc<ElementTable>| previous.is_none_or(|old| old.elements.list != table.elements.list);
            if let Some(table) = self.latest().filter(is_new) {
                return table;
            }
            news.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::frame_at;
    use futures_util::FutureExt;
    use futures_util::future::join;
    use tokio::time::sleep;

    fn table(name: &str, frame_seq: u64) -> AxElements {
        AxElements {
            table: name.into(),
            frame_seq,
            frame: [1000, 800],
            elements: Some(vec![]),
            truncated: None,
            unchanged: None,
        }
    }

    fn unchanged(name: &str, frame_seq: u64) -> AxElements {
        AxElements {
            elements: None,
            unchanged: Some(true),
            ..table(name, frame_seq)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn waits_a_moment_for_the_table_of_the_frame() {
        let store = ElementStore::default();
        let start = Instant::now();
        assert_eq!(store.wait_for(&frame_at(1, 0.0), TABLE_WAIT).await, None);
        assert!(start.elapsed().is_zero());

        store.receive(table("a", 1)).unwrap();
        let (second, third) = (frame_at(2, 0.0), frame_at(3, 0.0));
        let (found, ()) = join(store.wait_for(&second, TABLE_WAIT), async {
            sleep(Duration::from_millis(100)).await;
            store.receive(unchanged("a", 2)).unwrap();
        })
        .await;
        assert_eq!((found.unwrap().frame_seq, start.elapsed().as_millis()), (2, 100));
        assert!(store.read_for(&second).is_some() && store.read_for(&third).is_none());
        // The older one after the wait: it may still be right.
        assert!(store.wait_for(&third, TABLE_WAIT).await.is_some());
        assert_eq!(start.elapsed().as_millis(), 400);
    }

    #[tokio::test(start_paused = true)]
    async fn the_first_one_is_worth_the_wait_when_it_comes() {
        let store = ElementStore::expecting();
        let first = frame_at(1, 0.0);
        let (found, ()) = join(store.wait_for(&first, TABLE_WAIT), async {
            sleep(Duration::from_millis(100)).await;
            store.receive(table("a", 1)).unwrap();
        })
        .await;
        assert_eq!(found.unwrap().elements.list, "a");
        assert_eq!(ElementStore::expecting().wait_for(&first, TABLE_WAIT).await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_table_for_another_size_is_no_table() {
        let store = ElementStore::default();
        store.receive(table("a", 5)).unwrap();
        let mut frame = frame_at(1, 0.0);
        frame.width += 1;
        assert_eq!(store.wait_for(&frame, TABLE_WAIT).await, None);
    }

    #[test]
    fn a_table_still_holds_only_when_it_is_that_one() {
        let store = ElementStore::default();
        store.receive(table("a", 5)).unwrap();
        let resized = AxElements {
            frame: [800, 1000],
            ..unchanged("a", 8)
        };
        for (told, frame_seq) in [
            (unchanged("b", 7), 5),
            (resized, 5),
            (unchanged("a", 4), 5),
            (unchanged("a", 6), 6),
        ] {
            store.receive(told).unwrap();
            assert_eq!(store.latest().unwrap().frame_seq, frame_seq);
        }
    }

    #[tokio::test]
    async fn next_waits_for_another_table() {
        let store = ElementStore::default();
        store.receive(table("a", 1)).unwrap();
        let first = store.next(None).await;
        store.receive(table("a", 2)).unwrap();
        assert!(store.next(Some(&first)).now_or_never().is_none());
        store.receive(table("b", 3)).unwrap();
        assert_eq!(store.next(Some(&first)).await.elements.list, "b");
    }
}
