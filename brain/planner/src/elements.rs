//! Waiting for the element table that matches a frame: the client reads
//! accessibility just after it sends the frame.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::Frame;
use freefall_lines::elements::{self, ElementTable};
use serde_json::{Map, Value};
use tokio::sync::Notify;
use tokio::time::{Instant, timeout_at};

/// How long a turn waits for the table read for its frame.
pub const TABLE_WAIT: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct ElementStore {
    store: RefCell<elements::ElementStore>,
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

    /// A table from the client, or its word that the last one still holds.
    pub fn receive(&self, data: &Map<String, Value>) -> Result<(), &'static str> {
        self.store.borrow_mut().receive(data)?;
        self.news.notify_waiters();
        Ok(())
    }

    pub fn clear(&self) {
        self.store.borrow_mut().clear();
    }

    pub fn latest(&self) -> Option<Rc<ElementTable>> {
        self.store.borrow().latest.clone()
    }

    /// The newest table for a frame of this size, however old.
    pub fn sized_for(&self, frame: &Frame) -> Option<Rc<ElementTable>> {
        self.latest()
            .filter(|t| t.fits(frame.width.into(), frame.height.into()))
    }

    /// The table read at or after this frame, if it is here already.
    pub fn read_for(&self, frame: &Frame) -> Option<Rc<ElementTable>> {
        self.sized_for(frame).filter(|t| t.frame_seq >= frame.seq as i64)
    }

    /// The table for `frame`, waiting up to `limit` for one that was read at
    /// or after it. The older one when none comes: it may still be right.
    /// Nobody waits for a client that never sent a table and may have none.
    pub async fn wait_for(&self, frame: &Frame, limit: Duration) -> Option<Rc<ElementTable>> {
        let end = Instant::now() + limit;
        loop {
            let news = self.news.notified();
            let waits = match self.latest() {
                Some(table) => table.frame_seq < frame.seq as i64,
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
            if let Some(table) = self.latest().filter(|t| previous.is_none_or(|p| p.table != t.table)) {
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
    use serde_json::json;
    use tokio::time::sleep;

    fn receive(store: &ElementStore, table: Value) {
        store.receive(table.as_object().unwrap()).unwrap();
    }

    fn table(name: &str, seq: i64) -> Value {
        json!({"table": name, "frame_seq": seq, "frame": [1000, 800], "elements": []})
    }

    #[tokio::test(start_paused = true)]
    async fn waits_a_moment_for_the_table_of_the_frame() {
        let store = ElementStore::default();
        let start = Instant::now();
        assert_eq!(store.wait_for(&frame_at(1, 0.0), TABLE_WAIT).await, None);
        assert!(start.elapsed().is_zero());

        receive(&store, table("a", 1));
        let (second, third) = (frame_at(2, 0.0), frame_at(3, 0.0));
        let (found, ()) = join(store.wait_for(&second, TABLE_WAIT), async {
            sleep(Duration::from_millis(100)).await;
            receive(
                &store,
                json!({"table": "a", "unchanged": true, "frame_seq": 2, "frame": [1000, 800]}),
            );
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
            receive(&store, table("a", 1));
        })
        .await;
        assert_eq!(found.unwrap().table, "a");
        assert_eq!(ElementStore::expecting().wait_for(&first, TABLE_WAIT).await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_table_for_another_size_is_no_table() {
        let store = ElementStore::default();
        receive(&store, table("a", 5));
        let mut frame = frame_at(1, 0.0);
        frame.width += 1;
        assert_eq!(store.wait_for(&frame, TABLE_WAIT).await, None);
    }

    #[tokio::test]
    async fn next_waits_for_another_table() {
        let store = ElementStore::default();
        receive(&store, table("a", 1));
        let first = store.next(None).await;
        receive(&store, table("a", 2));
        assert!(store.next(Some(&first)).now_or_never().is_none());
        receive(&store, table("b", 3));
        assert_eq!(store.next(Some(&first)).await.table, "b");
    }
}
