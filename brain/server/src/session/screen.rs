//! The screen as the app shows it: frames, what is known about them, and the
//! elements on them.

use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::{Frame, FrameRing, SessionClock};
use freefall_picture::jpeg_size;
use freefall_planner::{ElementStore, FrameHold};
use freefall_protocol::brain::{AxElements, FrameMeta};
use freefall_text::text::is_printable;

const MAX_PIXELS: usize = 16_000_000;
const MAX_REASON: usize = 200;
/// How long a line waits for a frame it can act on.
const FRESH_WITHIN: Duration = Duration::from_secs(5);

pub struct Screen {
    pub ring: Rc<FrameRing>,
    pub hold: Rc<FrameHold>,
    pub elements: Rc<ElementStore>,
    clock: SessionClock,
}

impl Screen {
    /// `size`: how many frames to keep.
    pub fn new(size: usize, elements: ElementStore, clock: SessionClock) -> Screen {
        Screen {
            ring: Rc::new(FrameRing::new(size)),
            hold: Rc::default(),
            elements: Rc::new(elements),
            clock,
        }
    }

    /// A screenshot the app sent at `ts` on its clock.
    pub fn show(&self, ts: f64, seq: u32, jpeg: &[u8]) -> Result<(), String> {
        let last = self.ring.newest();
        if last.as_ref().is_some_and(|last| u64::from(seq) <= last.seq) {
            return Err("a frame from before the last one".into());
        }
        let now = self.clock.now();
        // The app says that nothing changed by sending the same bytes.
        let same = last.filter(|last| *last.jpeg == *jpeg);
        let mut frame = match &same {
            Some(last) => Frame::new(last.jpeg.clone(), last.width, last.height, now),
            None => {
                let (width, height) = jpeg_size(jpeg).map_err(|e| e.to_string())?;
                if width * height > MAX_PIXELS {
                    return Err("frame too large".into());
                }
                Frame::new(jpeg, width as u32, height as u32, now)
            }
        };
        frame.changed = same.is_none();
        frame.seq = seq.into();
        frame.client_ts = Some(ts);
        frame.hold_generation = self.hold.mark();
        self.ring.push(frame);
        Ok(())
    }

    /// What the app says about a frame, after its pixels.
    pub fn describe(&self, details: FrameMeta) {
        if let Some(frame) = self.ring.find(|frame| frame.seq == details.seq) {
            frame.describe(details);
        }
        self.ring.notify();
    }

    /// The elements on a frame, as accessibility lists them.
    pub fn list(&self, told: AxElements) -> Result<(), String> {
        Ok(self.elements.receive(told)?)
    }

    /// The app stopped sending the screen, with its reason, or sends it again.
    pub fn held(&self, why: Option<String>) -> Result<(), String> {
        if let Some(why) = &why
            && (why.is_empty() || why.chars().count() > MAX_REASON || !is_printable(why))
        {
            return Err("invalid frames_held".into());
        }
        self.hold.report(why);
        self.ring.notify();
        Ok(())
    }

    /// The app shows it as it is now.
    pub fn is_seen(&self) -> bool {
        self.ring.find(|frame| self.hold.trusts(frame)).is_some()
    }

    /// Wait until it can be seen, also while the app keeps it back.
    pub async fn comes(&self, within: Duration) -> bool {
        self.ring
            .wait_for(|frame| self.hold.trusts(frame), within)
            .await
            .is_some()
    }

    /// Wait for a frame that a line written outside a task can act on. The
    /// line was meant for the screen as it was: it is refused when the app
    /// hides something meanwhile.
    pub async fn fresh(&self) -> Result<(), String> {
        if self.hold.is_on() {
            return Err(self.hold.message());
        }
        let before = self.hold.mark();
        let held = || self.hold.mark() != before;
        let found = self
            .ring
            .wait_for(|frame| held() || self.hold.trusts(frame), FRESH_WITHIN)
            .await;
        match found {
            _ if held() => Err(self.hold.message()),
            Some(_) => Ok(()),
            None => Err("waiting for a fresh frame".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use freefall_picture::Picture;
    use futures_util::future::join;
    use tokio::time::{Instant, advance, sleep};

    use super::*;

    fn jpeg(level: u8) -> Vec<u8> {
        let (width, height) = (16, 8);
        let rgb = vec![level; width * height * 3];
        Picture { width, height, rgb }.to_jpeg(80)
    }

    fn screen() -> Screen {
        Screen::new(4, ElementStore::default(), SessionClock::start())
    }

    #[tokio::test(start_paused = true)]
    async fn a_frame_knows_its_size_its_time_and_whether_it_is_new() {
        let screen = screen();
        advance(Duration::from_secs(2)).await;
        screen.show(0.5, 17, &jpeg(90)).unwrap();
        let frame = screen.ring.newest().unwrap();
        assert_eq!((frame.width, frame.height, frame.t, frame.seq), (16, 8, 2.0, 17));
        assert_eq!((frame.client_ts, frame.changed), (Some(0.5), true));
        screen.show(0.6, 18, &jpeg(90)).unwrap();
        let same = screen.ring.newest().unwrap();
        assert!(!same.changed && same.seq == 18 && std::sync::Arc::ptr_eq(&frame.jpeg, &same.jpeg));
        screen.show(0.7, 19, &jpeg(200)).unwrap();
        assert!(screen.ring.newest().unwrap().changed);
    }

    #[tokio::test]
    async fn refuses_what_is_old_or_not_a_picture() {
        let screen = screen();
        screen.show(0.0, 5, &jpeg(90)).unwrap();
        assert!(screen.show(0.0, 5, &jpeg(80)).is_err());
        assert!(screen.show(0.0, 6, b"no picture").is_err());
        assert_eq!(screen.ring.newest().unwrap().seq, 5);
    }

    #[tokio::test]
    async fn learns_the_details_of_a_frame_it_has() {
        let screen = screen();
        screen.show(1.0, 5, &jpeg(90)).unwrap();
        let details = |seq| FrameMeta {
            seq,
            display: Some(7),
            captured: Some(0.9),
            ..FrameMeta::default()
        };
        screen.describe(details(4));
        assert!(screen.ring.newest().unwrap().details().is_none());
        screen.describe(details(5));
        assert_eq!(screen.ring.newest().unwrap().captured(), Some(0.9));
    }

    #[tokio::test(start_paused = true)]
    async fn a_line_waits_for_a_frame_from_after_the_last_stop() {
        let screen = screen();
        screen.show(0.0, 1, &jpeg(90)).unwrap();
        assert_eq!(screen.fresh().await, Ok(()));
        screen.hold.stopped(0.0);
        let start = Instant::now();
        let (fresh, ()) = join(screen.fresh(), async {
            sleep(Duration::from_secs(1)).await;
            screen.show(1.0, 2, &jpeg(90)).unwrap();
        })
        .await;
        assert_eq!((fresh, start.elapsed().as_secs()), (Ok(()), 1));
        screen.hold.stopped(9.0);
        assert_eq!(screen.fresh().await, Err("waiting for a fresh frame".into()));
    }

    #[tokio::test(start_paused = true)]
    async fn it_is_seen_again_after_the_app_hid_something() {
        let screen = screen();
        assert!(!screen.is_seen());
        screen.show(0.0, 1, &jpeg(90)).unwrap();
        assert!(screen.is_seen() && screen.comes(Duration::ZERO).await);
        screen.held(Some("a password field".into())).unwrap();
        assert!(!screen.is_seen() && !screen.comes(Duration::from_secs(1)).await);
        let (comes, ()) = join(screen.comes(Duration::from_secs(3)), async {
            sleep(Duration::from_secs(2)).await;
            screen.held(None).unwrap();
            screen.show(0.1, 2, &jpeg(90)).unwrap();
        })
        .await;
        assert!(comes);
    }

    #[tokio::test(start_paused = true)]
    async fn a_line_is_refused_when_the_app_hides_something() {
        let screen = screen();
        screen.show(0.0, 1, &jpeg(90)).unwrap();
        screen.held(Some("a password field".into())).unwrap();
        let refused = screen.fresh().await.unwrap_err();
        assert!(refused.contains("a password field"), "{refused}");
        screen.held(None).unwrap();
        // Hidden again, and shown again, while the line waits.
        let (refused, ()) = join(screen.fresh(), async {
            sleep(Duration::from_millis(10)).await;
            screen.held(Some("a password field".into())).unwrap();
            screen.held(None).unwrap();
            screen.show(0.1, 2, &jpeg(90)).unwrap();
        })
        .await;
        assert!(refused.unwrap_err().contains("fresh frame"));
        assert_eq!(screen.fresh().await, Ok(()));
        for bad in [String::new(), "a\nb".into(), "x".repeat(201)] {
            assert!(screen.held(Some(bad)).is_err());
        }
    }
}
