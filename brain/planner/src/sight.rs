//! The pixels a line is about: did they change, cut them out, enlarge them.

use std::rc::Rc;

use freefall_kernel::Frame;
use freefall_kernel::job::off_thread;
use freefall_kernel::ring::FrameRing;
use freefall_lines::{self as lines, Command, Verb};
use freefall_picture::{Area, Picture};

use crate::hands::Copied;

/// For this long after the model saw the screen, a line acts without looking
/// again.
const TRUSTED_S: f64 = 1.5;
/// Pixels around the point that must not have changed.
const AROUND: i64 = 8;
/// A zoom enlarges what it shows up to this side, and at most this much.
const ZOOM_SIDE: f64 = 640.0;
const ZOOM_MOST: f64 = 4.0;
const ZOOM_QUALITY: u8 = 80;

/// The place a line acts on looks different from what the model saw.
/// Element lines are never stale: the client reads the element again. Nor is
/// `inspect`, which posts nothing and cuts from the frame the model saw.
pub async fn changed_under(cmd: &Command, seen: &Rc<Frame>, ring: &FrameRing, now: f64) -> bool {
    let looks = cmd.target().is_some() || matches!(cmd.verb, Verb::Inspect(_));
    if looks || now - seen.t <= TRUSTED_S {
        return false;
    }
    let (Some((x, y)), Some((u, v)), Some(newest)) = (cmd.point(), cmd.end_point(), ring.newest()) else {
        return false;
    };
    if Rc::ptr_eq(seen, &newest) {
        return false;
    }
    let display = |f: &Frame| f.details().as_ref().and_then(|d| d.display);
    if !seen.same_size(&newest) || display(seen) != display(&newest) {
        return true;
    }
    if seen.jpeg == newest.jpeg {
        return false;
    }
    let (left, top) = (x.min(u) - AROUND, y.min(v) - AROUND);
    let (w, h) = (x.max(u) + AROUND + 1 - left, y.max(v) + AROUND + 1 - top);
    let Some(area) = area(seen, left, top, w, h) else {
        return true;
    };
    let (before, after) = (seen.jpeg.clone(), newest.jpeg.clone());
    off_thread(
        move || match (Picture::from_jpeg(&before), Picture::from_jpeg(&after)) {
            (Ok(before), Ok(after)) => !before.same_in(&after, area),
            _ => true,
        },
    )
    .await
}

fn area(frame: &Frame, x: i64, y: i64, w: i64, h: i64) -> Option<Area> {
    Area::within(x, y, w, h, frame.width as usize, frame.height as usize)
}

/// What `make` makes of a part of the frame, all of it beside the brain's one
/// thread.
async fn cut<T: Send + 'static>(
    lines::Area { x, y, w, h }: lines::Area,
    frame: &Frame,
    make: impl FnOnce(Picture) -> T + Send + 'static,
) -> Option<(Area, T)> {
    let area = area(frame, x, y, w, h)?;
    let jpeg = frame.jpeg.clone();
    let made = off_thread(move || Picture::from_jpeg(&jpeg).ok().map(|p| make(p.crop(area)))).await?;
    Some((area, made))
}

/// A part of the frame for the clipboard.
pub async fn copy(area: lines::Area, frame: &Frame) -> Option<Copied> {
    let copied = cut(area, frame, |picture| Copied {
        png: picture.to_png(),
        width: picture.width as u32,
        height: picture.height as u32,
    });
    copied.await.map(|(_, copied)| copied)
}

/// One enlarged, for the model's next turn.
pub async fn zoom(area: lines::Area, frame: &Frame) -> Option<(Area, Rc<Frame>)> {
    let zoomed = cut(area, frame, |picture| {
        let scale = (ZOOM_SIDE / picture.width.max(picture.height) as f64).min(ZOOM_MOST);
        let picture = if scale > 1.0 { picture.enlarged(scale) } else { picture };
        (
            picture.to_jpeg(ZOOM_QUALITY),
            picture.width as u32,
            picture.height as u32,
        )
    });
    let (area, (jpeg, width, height)) = zoomed.await?;
    Some((area, Rc::new(Frame::new(jpeg, width, height, frame.t))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{element, line, line_on, screen};

    /// A screen with a white square, `seq` and `t` as given.
    fn at(seq: u64, t: f64, square: Option<Area>) -> Rc<Frame> {
        Rc::new(screen(seq, t, square))
    }

    const SQUARE: Option<Area> = Some(Area {
        left: 400,
        top: 300,
        right: 440,
        bottom: 340,
    });

    async fn changed(text: &str, seen: &Rc<Frame>, newest: &Rc<Frame>, now: f64) -> bool {
        let ring = FrameRing::new(2);
        ring.push((**newest).clone());
        changed_under(&line(text), seen, &ring, now).await
    }

    #[tokio::test]
    async fn only_a_change_where_the_line_acts_is_stale() {
        let (seen, newest) = (at(1, 0.0, None), at(2, 5.0, SQUARE));
        for (text, stale) in [
            ("click 420 320", true),
            ("click 100 100", false),
            ("drag 100 100 420 320", true),
            ("press return", false),
            ("inspect 400 300 50 50", false),
        ] {
            assert_eq!(changed(text, &seen, &newest, 6.0).await, stale, "{text}");
        }
        assert!(
            !changed("click 420 320", &seen, &newest, 1.5).await,
            "the model just saw it"
        );
        assert!(
            !changed("click 420 320", &seen, &at(2, 5.0, None), 6.0).await,
            "nothing changed"
        );
        let ring = FrameRing::new(2);
        ring.push((*newest).clone());
        let button = line_on("press #1", &element("AXButton", "Send"));
        assert!(!changed_under(&button, &seen, &ring, 6.0).await);
    }

    #[tokio::test]
    async fn another_display_or_size_is_stale() {
        let (seen, mut other) = (at(1, 0.0, None), screen(2, 5.0, None));
        other.width -= 1;
        assert!(changed("click 1 1", &seen, &Rc::new(other), 6.0).await);
    }

    #[tokio::test]
    async fn a_zoom_shows_the_area_bigger() {
        let frame = at(1, 0.0, SQUARE);
        let square = lines::Area {
            x: 400,
            y: 300,
            w: 40,
            h: 40,
        };
        let (area, zoom) = zoom(square, &frame).await.unwrap();
        assert_eq!((area.left, area.bottom, zoom.width, zoom.height), (400, 340, 160, 160));
        let picture = Picture::from_jpeg(&zoom.jpeg).unwrap();
        assert!(picture.rgb.iter().all(|v| *v > 200));
    }

    #[tokio::test]
    async fn a_copy_is_a_png_of_the_area() {
        let area = lines::Area {
            x: 980,
            y: 300,
            w: 40,
            h: 30,
        };
        let copied = copy(area, &at(1, 0.0, None)).await.unwrap();
        // What is outside of the screen is not there.
        assert_eq!((copied.width, copied.height), (20, 30));
        assert_eq!(copied.png[16..24], [0, 0, 0, 20, 0, 0, 0, 30], "it says so itself");
    }
}
