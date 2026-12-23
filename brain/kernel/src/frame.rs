//! One screenshot as every part of the brain sees it.

use std::cell::{Ref, RefCell};
use std::sync::Arc;

use freefall_protocol::brain::FrameMeta;

/// One captured, downscaled, JPEG-encoded screen frame.
#[derive(Debug, Clone)]
pub struct Frame {
    /// Shared, so a copy for another thread costs nothing.
    pub jpeg: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    /// Session seconds when the brain received it.
    pub t: f64,
    pub seq: u64,
    /// Its pixels differ from the frame before it.
    pub changed: bool,
    /// The client's clock when it sent the frame.
    pub client_ts: Option<f64>,
    /// Which frame hold it came after (`Session::frame_hold`); -1 while one is on.
    pub hold_generation: i64,
    details: RefCell<Option<FrameMeta>>,
}

impl Frame {
    pub fn new(jpeg: impl Into<Arc<[u8]>>, width: u32, height: u32, t: f64) -> Frame {
        Frame {
            jpeg: jpeg.into(),
            width,
            height,
            t,
            seq: 0,
            changed: true,
            client_ts: None,
            hold_generation: 0,
            details: RefCell::new(None),
        }
    }

    /// What the client says about these pixels. It arrives after them, so a
    /// frame already in the ring learns it in place. A capture time later
    /// than the frame's own send time is not a real one and is dropped.
    pub fn describe(&self, mut details: FrameMeta) {
        let sent = self.client_ts;
        details.captured = details
            .captured
            .filter(|c| c.is_finite() && sent.is_some_and(|ts| *c <= ts));
        *self.details.borrow_mut() = Some(details);
    }

    /// `None` until the client's description of this frame arrived.
    pub fn details(&self) -> Ref<'_, Option<FrameMeta>> {
        self.details.borrow()
    }

    /// When the pixels were captured, on the client's clock.
    pub fn captured(&self) -> Option<f64> {
        self.details().as_ref().and_then(|d| d.captured)
    }

    /// Where it changed, as x, y, width and height in its pixels, if the client
    /// said so. Nothing changed: no size.
    pub fn changed_area(&self) -> Option<[i64; 4]> {
        match self.details().as_ref()?.changed_rect.as_deref()? {
            [] => Some([0; 4]),
            rect => rect.try_into().ok(),
        }
    }

    pub fn same_size(&self, other: &Frame) -> bool {
        (self.width, self.height) == (other.width, other.height)
    }

    /// Whether this frame shows the screen after an input: by capture time
    /// when both are known on the client's clock (`client_t`: when the client
    /// posted the input), else by when the frame arrived.
    pub fn shows_after(&self, t: f64, client_t: Option<f64>) -> bool {
        match (self.captured(), client_t) {
            (Some(captured), Some(posted)) => captured > posted,
            _ => self.t > t,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(captured: Option<f64>) -> FrameMeta {
        FrameMeta {
            seq: 1,
            display: None,
            region: None,
            changed_rect: None,
            windows: None,
            captured,
        }
    }

    #[test]
    fn a_capture_time_after_the_send_time_is_dropped() {
        let mut f = Frame::new(vec![1], 10, 10, 5.0);
        f.client_ts = Some(100.0);
        f.describe(meta(Some(100.5)));
        assert_eq!(f.captured(), None);
        f.describe(meta(Some(99.9)));
        assert_eq!(f.captured(), Some(99.9));
    }

    #[test]
    fn it_knows_where_it_changed_when_the_client_says_so() {
        let f = Frame::new(vec![1], 10, 10, 5.0);
        assert_eq!(f.changed_area(), None);
        for (told, area) in [
            (Some(vec![1, 2, 3, 4]), Some([1, 2, 3, 4])),
            (Some(vec![]), Some([0; 4])),
            (Some(vec![1, 2]), None),
            (None, None),
        ] {
            f.describe(FrameMeta {
                changed_rect: told,
                ..meta(None)
            });
            assert_eq!(f.changed_area(), area);
        }
    }

    #[test]
    fn capture_time_decides_over_arrival_time() {
        let mut f = Frame::new(vec![1], 10, 10, 5.0);
        f.client_ts = Some(100.0);
        f.describe(meta(Some(99.0)));
        assert!(
            !f.shows_after(1.0, Some(99.5)),
            "captured before the input, however late it arrived"
        );
        assert!(
            f.shows_after(9.0, Some(98.5)),
            "captured after it, however early the frame came"
        );
        assert!(f.shows_after(4.9, None));
    }
}
