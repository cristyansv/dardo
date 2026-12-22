//! Shows a service the screen: when it changed, as often as the service takes
//! it, and only the part that changed where every screenshot is billed.

use std::convert::Infallible;
use std::rc::Rc;

use freefall_kernel::Frame;
use freefall_kernel::job::off_thread;
use freefall_live::{Eyes, VISIBLY};
use freefall_picture::{Area, Gray, Picture};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::pace::Pace;
use crate::service::{Facts, Input, Shot};

/// Screenshots are compared as copies with this longest side: what does not
/// show in one of these is too little to send.
const COMPARED: usize = 160;
/// A change in less than this share of the screen goes as a part of it.
const SMALL: f64 = 0.3;
/// Around what changed, in pixels.
const MARGIN: usize = 24;
/// Of a part, and of a screenshot that had to be made smaller.
const QUALITY: (u8, u8) = (75, 80);

pub struct Screen {
    pub eyes: Eyes,
    pub facts: Facts,
    pub pace: Rc<Pace>,
    pub service: UnboundedSender<Input>,
}

/// The last screen the service saw.
struct Shown {
    at: Instant,
    frame: Rc<Frame>,
    small: Gray,
    /// So many of the last ones were parts.
    parts: usize,
}

impl Screen {
    /// For as long as the conversation goes on.
    pub async fn show(self) -> Infallible {
        let (mut seen, mut shown) = (f64::NEG_INFINITY, None);
        loop {
            self.eyes.newer_than(seen).await;
            self.pace.due(shown.as_ref().map(|shown: &Shown| shown.at)).await;
            // Not the one that came first: that one is old by now, or hidden.
            if let Some(frame) = self.eyes.look() {
                seen = frame.t;
                shown = self.send(frame, shown.as_ref()).await.or(shown);
            }
        }
    }

    /// `None`: there was nothing new in it, or it did not get there.
    async fn send(&self, frame: Rc<Frame>, last: Option<&Shown>) -> Option<Shown> {
        if last.is_some_and(|last| last.frame.jpeg == frame.jpeg) {
            return None;
        }
        let comparable = last.filter(|last| last.frame.same_size(&frame));
        let parts = comparable.map_or(0, |last| last.parts + 1);
        let look = Look {
            jpeg: frame.jpeg.clone(),
            before: comparable.map(|last| last.small.clone()),
            may_be_part: comparable.is_some() && self.facts.kept.is_some_and(|kept| parts < kept),
            longest: self.facts.longest_side.unwrap_or(usize::MAX),
        };
        let seen = off_thread(move || look.compare()).await?;
        let picture = seen.instead.map_or_else(
            || frame.clone(),
            |(jpeg, width, height)| Rc::new(Frame::new(jpeg, width as u32, height as u32, frame.t)),
        );
        let parts = if seen.part.is_some() { parts } else { 0 };
        let (sent, written) = oneshot::channel();
        let shot = Shot {
            frame: picture,
            part: seen.part,
            sent,
        };
        // Until it is written, a newer one would only wait behind it.
        self.service.send(Input::Screen(shot)).ok()?;
        written.await.ok()?;
        Some(Shown {
            at: Instant::now(),
            frame,
            small: seen.small,
            parts,
        })
    }
}

/// Work for another thread.
struct Look {
    jpeg: std::sync::Arc<[u8]>,
    /// What the service saw last, when the two can be compared.
    before: Option<Gray>,
    may_be_part: bool,
    longest: usize,
}

struct Seen {
    small: Gray,
    /// The JPEG to send in place of the screenshot, its width and its height.
    instead: Option<(Vec<u8>, usize, usize)>,
    /// Which part of the screen that is.
    part: Option<String>,
}

impl Look {
    /// `None`: nothing changed, or it is no picture.
    fn compare(self) -> Option<Seen> {
        let gray = Gray::from_jpeg(&self.jpeg).ok()?;
        let (width, height) = (gray.width, gray.height);
        let small = gray.shrunk(COMPARED);
        let changed = match &self.before {
            Some(before) => before.difference(&small, VISIBLY)?,
            None => small.whole(),
        };
        let share = pixels(changed) as f64 / pixels(small.whole()) as f64;
        let (instead, part) = if self.may_be_part && share < SMALL {
            let area = on_screen(changed, (small.width, small.height), (width, height));
            let picture = Picture::from_jpeg(&self.jpeg).ok()?.crop(area);
            (Some((picture, QUALITY.0)), Some(about(area, width, height)))
        } else if width.max(height) > self.longest {
            let picture = Picture::from_jpeg(&self.jpeg).ok()?.shrunk(self.longest);
            (Some((picture, QUALITY.1)), None)
        } else {
            (None, None)
        };
        let instead = instead.map(|(picture, quality)| (picture.to_jpeg(quality), picture.width, picture.height));
        Some(Seen { small, instead, part })
    }
}

fn pixels(area: Area) -> usize {
    area.width() * area.height()
}

/// Where a change in the small copy is on the screen, and a little around it.
fn on_screen(changed: Area, small: (usize, usize), screen: (usize, usize)) -> Area {
    let from = |at: usize, small: usize, side: usize| (at * side / small).saturating_sub(MARGIN);
    let to = |at: usize, small: usize, side: usize| ((at * side).div_ceil(small) + MARGIN).min(side);
    Area {
        left: from(changed.left, small.0, screen.0),
        top: from(changed.top, small.1, screen.1),
        right: to(changed.right, small.0, screen.0),
        bottom: to(changed.bottom, small.1, screen.1),
    }
}

fn about(area: Area, width: usize, height: usize) -> String {
    format!(
        "Screen update: only the region x={} y={} w={} h={} of the {width}x{height} screen changed; this image is that \
         region.",
        area.left,
        area.top,
        area.width(),
        area.height()
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_kernel::Frame;
    use freefall_kernel::job::unless;
    use freefall_live::testing::{World, screen, view};
    use freefall_picture::{Gray, Picture};
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
    use tokio::time::{Instant, sleep, timeout};

    use super::*;
    use crate::pace::Work;
    use crate::service::Shot;
    use crate::testing::facts;

    struct Service(UnboundedReceiver<Input>);

    impl Service {
        /// The next screenshot, if there is one within a minute. It was sent.
        async fn sees(&mut self) -> Option<(Rc<Frame>, Option<String>)> {
            let Shot { frame, part, sent } = self.gets().await?;
            sent.send(()).unwrap();
            // It is known now.
            sleep(Duration::from_millis(1)).await;
            Some((frame, part))
        }

        async fn gets(&mut self) -> Option<Shot> {
            match timeout(Duration::from_secs(60), self.0.recv()).await.ok()?? {
                Input::Screen(shot) => Some(shot),
                other => panic!("{other:?}"),
            }
        }
    }

    /// Run `test` beside a screen that is shown.
    async fn shown<T>(world: &World, facts: Facts, test: impl AsyncFnOnce(Service, Rc<Pace>) -> T) -> T {
        let (service, inputs) = unbounded_channel();
        let pace = Rc::new(Pace::new(&facts));
        let screen = Screen {
            eyes: world.eyes(),
            facts,
            pace: pace.clone(),
            service,
        };
        match unless(test(Service(inputs), pace), screen.show()).await {
            Err(result) => result,
            Ok(never) => match never {},
        }
    }

    #[tokio::test(start_paused = true)]
    async fn sends_a_screenshot_as_it_is_and_only_when_something_changed() {
        let world = World::new();
        shown(&world, facts(), async |mut service, _| {
            let (first, part) = service.sees().await.unwrap();
            assert!(Rc::ptr_eq(&first, &world.ring.newest().unwrap()) && part.is_none());
            // The same picture again, with the same bytes and with others.
            world.push_screen(1.0, None);
            assert!(service.sees().await.is_none());
            let same = Picture::from_jpeg(&first.jpeg).unwrap().to_jpeg(60);
            world.ring.push(Frame::new(same, 320, 240, 2.0));
            assert!(service.sees().await.is_none());
            world.ring.push(Frame::new(*b"not a picture", 320, 240, 3.0));
            assert!(service.sees().await.is_none());
            world.push_screen(4.0, Some((0, 0)));
            assert_eq!(service.sees().await.unwrap().0.t, 4.0);
            // Another display.
            world.ring.push(view(5.0, 400, 240, 90));
            assert_eq!(service.sees().await.unwrap().0.t, 5.0);
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn waits_until_it_is_due_and_then_sends_the_newest() {
        let world = World::new();
        shown(&world, facts(), async |mut service, pace| {
            service.sees().await.unwrap();
            let start = Instant::now();
            for (t, x) in [(0.1, 0), (0.5, 40), (2.5, 80)] {
                sleep(Duration::from_secs_f64(t) - start.elapsed()).await;
                world.push_screen(t, Some((x, 0)));
            }
            assert_eq!(service.sees().await.unwrap().0.t, 2.5);
            assert_eq!(start.elapsed().as_millis() / 10, 300);
            pace.works(Work::Something);
            world.push_screen(4.0, None);
            service.sees().await.unwrap();
            assert_eq!(start.elapsed().as_millis() / 10, 400);
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn never_sends_what_the_app_hides() {
        let world = World::new();
        shown(&world, facts(), async |mut service, _| {
            service.sees().await.unwrap();
            // It is shown while the next one is not due yet, and hidden then.
            world.push_screen(1.0, Some((0, 0)));
            sleep(Duration::from_secs(1)).await;
            world.hold.report(Some("a password field".into()));
            world.push_screen(2.0, Some((40, 40)));
            assert!(service.sees().await.is_none());
            world.hold.report(None);
            world.ring.notify();
            assert!(service.sees().await.is_none());
            let mut fresh = screen(3.0, Some((80, 80)));
            fresh.hold_generation = world.hold.mark();
            world.ring.push(fresh);
            assert_eq!(service.sees().await.unwrap().0.t, 3.0);
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_small_change_goes_as_the_part_that_changed() {
        let world = World::new();
        let billed = Facts {
            kept: Some(2),
            ..facts()
        };
        shown(&world, billed, async |mut service, _| {
            service.sees().await.unwrap();
            world.push_screen(1.0, Some((100, 100)));
            let (part, words) = service.sees().await.unwrap();
            assert_eq!(
                words.unwrap(),
                "Screen update: only the region x=76 y=76 w=88 h=88 of the 320x240 screen changed; this image is that \
                 region."
            );
            assert_eq!((part.width, part.height, part.t), (88, 88, 1.0));
            let picture = Picture::from_jpeg(&part.jpeg).unwrap();
            assert_eq!((picture.width, picture.height), (88, 88));
            let gray = |x: usize, y: usize| picture.rgb[(y * 88 + x) * 3];
            assert!(
                gray(44, 44) > 245 && gray(4, 4) < 100,
                "{} {}",
                gray(44, 44),
                gray(4, 4)
            );
            // At the edge there is less around it.
            world.push_screen(2.0, None);
            service.sees().await.unwrap();
            world.push_screen(3.0, Some((0, 200)));
            let words = service.sees().await.unwrap().1.unwrap();
            assert!(words.contains("x=0 y=176 w=64 h=64 "), "{words}");
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_part_only_where_a_whole_screen_is_kept_with_it() {
        // Two small changes, a new screen, and a small change on that one.
        let frames = |t| match t {
            1 => screen(1.0, Some((40, 40))),
            2 => screen(2.0, Some((120, 80))),
            3 => view(3.0, 320, 240, 200),
            _ => {
                let mut picture = Picture::from_jpeg(&view(0.0, 320, 240, 200).jpeg).unwrap();
                picture.rgb[..320 * 3 * 40].fill(0);
                Frame::new(picture.to_jpeg(90), 320, 240, 4.0)
            }
        };
        for (kept, expected) in [
            (None, "FFFFF"),
            (Some(1), "FFFFF"),
            (Some(2), "FCFFC"),
            (Some(3), "FCCFC"),
        ] {
            let world = World::new();
            let sent = shown(&world, Facts { kept, ..facts() }, async |mut service, _| {
                let mut sent = String::new();
                for t in 0..5 {
                    if t > 0 {
                        world.ring.push(frames(t));
                    }
                    let (frame, part) = service.sees().await.unwrap();
                    assert_eq!(part.is_none(), Rc::ptr_eq(&frame, &world.ring.newest().unwrap()));
                    sent.push(if part.is_none() { 'F' } else { 'C' });
                }
                sent
            })
            .await;
            assert_eq!(sent, expected, "{kept:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_did_not_get_there_was_not_seen() {
        let world = World::new();
        let billed = Facts {
            kept: Some(2),
            ..facts()
        };
        shown(&world, billed, async |mut service, _| {
            drop(service.gets().await.unwrap());
            // Nobody has the screen under this change.
            world.push_screen(1.0, Some((100, 100)));
            assert!(service.sees().await.unwrap().1.is_none());
            world.push_screen(2.0, Some((40, 40)));
            drop(service.gets().await.unwrap());
            // Back to what the service saw last.
            world.push_screen(3.0, Some((100, 100)));
            assert!(service.sees().await.is_none());
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_service_gets_no_more_pixels_than_it_takes() {
        let world = World::new();
        let limited = Facts {
            longest_side: Some(200),
            ..facts()
        };
        shown(&world, limited, async |mut service, _| {
            let (small, part) = service.sees().await.unwrap();
            assert_eq!((small.width, small.height, part), (200, 150, None));
            let picture = Gray::from_jpeg(&small.jpeg).unwrap();
            assert_eq!((picture.width, picture.height), (200, 150));
            let enough = view(1.0, 200, 100, 200);
            let enough = world.ring.push(enough);
            assert!(Rc::ptr_eq(&service.sees().await.unwrap().0, &enough));
        })
        .await;
    }
}
