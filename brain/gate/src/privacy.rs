//! Keeps the other apps on the screen from a model that may see only one.
//!
//! The client sends that app's windows where they are on the screen and
//! everything around them black. This looks at the pixels that arrived, in
//! case it did not. It is a check, not a proof: what is nearly black passes.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use freefall_kernel::Frame;
use freefall_picture::{Area, Picture};
use tokio::task::spawn_blocking;
use tokio::time::Instant;

/// `x, y, w, h` in the pixels of a frame, as the client gives them.
pub type Window = [i64; 4];
type Size = [u32; 2];

/// A pixel brighter than this shows something.
const LIT: u32 = 24;
/// How far JPEG bleeds over the edge of a window, in pixels.
const BLEED: i64 = 6;
/// The share of what lies outside the windows that may be lit.
const LIMIT: f64 = 0.005;
/// The same outside a box that somebody drew around the app by hand.
const BOX_LIMIT: f64 = 0.02;
/// How long frames of a new size may wait for the windows in them.
const MAX_HELD: Duration = Duration::from_secs(2);

/// Lets a frame pass only when it shows nothing outside the app's windows.
///
/// They are known per frame size, since a capture of another region changes
/// both. A frame of a new size does not pass until its windows are known. When
/// that takes too long, or a frame shows something else, the guard trips: no
/// later frame passes, and whoever runs the task stops it.
#[derive(Debug, Default)]
pub struct FrameGuard {
    windows: RefCell<HashMap<Size, Vec<Window>>>,
    unknown: Cell<Option<Size>>,
    held_since: Cell<Option<Instant>>,
    tripped: RefCell<Option<String>>,
}

impl FrameGuard {
    /// The app's windows in a frame of this size. None at all teaches nothing.
    pub fn learn(&self, size: Size, windows: &[Window]) {
        let windows: Vec<Window> = windows.iter().copied().filter(|&[_, _, w, h]| w > 0 && h > 0).collect();
        if windows.is_empty() {
            return;
        }
        self.windows.borrow_mut().insert(size, windows);
        if self.unknown.get() == Some(size) {
            self.unknown.set(None);
        }
    }

    /// The size of the frames that wait for `learn`.
    pub fn unknown(&self) -> Option<Size> {
        self.unknown.get()
    }

    /// Why nothing passes any more. Ask now and then too: held frames may stop
    /// arriving, and time trips the guard all the same.
    pub fn tripped(&self) -> Option<String> {
        if self.held_since.get().is_some_and(|since| since.elapsed() > MAX_HELD) {
            self.trip(format!("frames held (unknown size) for over {} s", MAX_HELD.as_secs()));
        }
        self.tripped.borrow().clone()
    }

    pub async fn passes(&self, frame: &Frame) -> bool {
        if self.tripped().is_some() {
            return false;
        }
        let size @ [w, h] = [frame.width, frame.height];
        let Some(windows) = self.windows.borrow().get(&size).cloned() else {
            self.unknown.set(Some(size));
            self.held_since
                .set(self.held_since.get().or_else(|| Some(Instant::now())));
            return false;
        };
        self.held_since.set(None);
        match lit_outside(frame, windows.into_iter().map(grown).collect()).await {
            // Another frame may have tripped it meanwhile.
            Ok(share) if share <= LIMIT => self.tripped().is_none(),
            Ok(share) => {
                let share = share * 100.0;
                self.trip(format!("{w}x{h} frame {share:.2}% lit outside the target's windows"));
                false
            }
            Err(_) => false,
        }
    }

    /// The first reason stays.
    fn trip(&self, why: String) {
        self.tripped.borrow_mut().get_or_insert(why);
    }
}

/// The window and what JPEG makes of its edge.
fn grown([x, y, w, h]: Window) -> Window {
    let more = |side: i64| side.saturating_add(2 * BLEED + 1);
    [x.saturating_sub(BLEED), y.saturating_sub(BLEED), more(w), more(h)]
}

/// Refuses a frame that shows something outside the box somebody drew around
/// the one app a service may see. The box: left, top, right and bottom, the
/// last column and row included.
pub async fn stays_inside(frame: &Frame, drawn: [i64; 4]) -> Result<(), String> {
    let share = lit_outside(frame, vec![boxed(drawn)]).await?;
    if share <= BOX_LIMIT {
        return Ok(());
    }
    let share = share * 100.0;
    Err(format!(
        "frame shows content outside the target app ({share:.1}% lit); refusing to continue"
    ))
}

fn boxed([left, top, right, bottom]: [i64; 4]) -> Window {
    let side = |from: i64, to: i64| to.saturating_sub(from).saturating_add(1);
    [left, top, side(left, right), side(top, bottom)]
}

/// The share of the pixels outside every window that show something. An error
/// when nobody can tell.
async fn lit_outside(frame: &Frame, windows: Vec<Window>) -> Result<f64, String> {
    let jpeg = frame.jpeg.clone();
    let size = (frame.width as usize, frame.height as usize);
    let look = move || {
        let picture = Picture::from_jpeg(&jpeg).map_err(|e| e.to_string())?;
        if (picture.width, picture.height) != size {
            return Err("the image does not have the size of its frame".into());
        }
        Ok(share_lit(&picture, &windows))
    };
    spawn_blocking(look).await.unwrap_or_else(|e| Err(e.to_string()))
}

fn share_lit(picture: &Picture, windows: &[Window]) -> f64 {
    let &Picture { width, height, .. } = picture;
    let windows = windows
        .iter()
        .filter_map(|&[x, y, w, h]| Area::within(x, y, w, h, width, height));
    let windows: Vec<Area> = windows.collect();
    let (mut lit, mut outside) = (0, 0);
    for (y, row) in picture.rgb.chunks_exact(width * 3).enumerate() {
        let mut in_row: Vec<&Area> = windows.iter().filter(|a| (a.top..a.bottom).contains(&y)).collect();
        in_row.sort_by_key(|a| a.left);
        let mut from = 0;
        // The end of the row closes the last stretch.
        for (left, right) in in_row.iter().map(|a| (a.left, a.right)).chain([(width, width)]) {
            if left > from {
                outside += left - from;
                lit += row[from * 3..left * 3]
                    .chunks_exact(3)
                    .filter(|rgb| is_lit(rgb))
                    .count();
            }
            from = from.max(right);
        }
    }
    lit as f64 / outside.max(1) as f64
}

/// Its gray level (ITU-R 601, as Pillow rounds it) is over `LIT`.
fn is_lit(rgb: &[u8]) -> bool {
    let [r, g, b] = [rgb[0], rgb[1], rgb[2]].map(u32::from);
    (r * 19595 + g * 38470 + b * 7471 + 0x8000) >> 16 > LIT
}

#[cfg(test)]
mod tests {
    use tokio::time::advance;

    use super::*;

    const SIZE: Size = [400, 300];
    const WINDOW: Window = [250, 150, 130, 130];
    const AROUND_IT: [i64; 4] = [240, 140, 380, 280];

    /// White where the app's window is, blue where another app shows.
    fn screen(other_app: Window) -> Frame {
        let mut rgb = vec![0; 400 * 300 * 3];
        for ([x, y, w, h], color) in [(other_app, [0x33, 0x66, 0xcc]), (WINDOW, [0xff; 3])] {
            for at in (y..y + h).flat_map(|y| (x..x + w).map(move |x| (y * 400 + x) as usize * 3)) {
                rgb[at..at + 3].copy_from_slice(&color);
            }
        }
        let [width, height] = SIZE.map(|side| side as usize);
        Frame::new(Picture { width, height, rgb }.to_jpeg(90), SIZE[0], SIZE[1], 0.0)
    }

    fn app_only() -> Frame {
        screen([0; 4])
    }

    fn whole_screen() -> Frame {
        screen([0, 0, 200, 120])
    }

    fn guard(size: Size) -> FrameGuard {
        let guard = FrameGuard::default();
        guard.learn(size, &[WINDOW]);
        guard
    }

    #[tokio::test]
    async fn only_the_apps_own_windows_pass() {
        let guard = guard(SIZE);
        assert!(guard.passes(&app_only()).await && guard.tripped().is_none());
        assert!(!guard.passes(&whole_screen()).await);
        let why = guard.tripped().unwrap();
        assert!(
            why.starts_with("400x300 frame 2") && why.ends_with("% lit outside the target's windows"),
            "{why}"
        );
        assert!(!guard.passes(&app_only()).await, "nothing passes a guard that tripped");
    }

    #[tokio::test]
    async fn a_little_text_of_another_app_is_enough_to_trip_it() {
        // 0.5% of what lies outside the window is about 500 pixels.
        for (other_app, passes) in [([20, 20, 20, 20], true), ([20, 20, 30, 20], false)] {
            assert_eq!(guard(SIZE).passes(&screen(other_app)).await, passes, "{other_app:?}");
        }
    }

    #[tokio::test]
    async fn nothing_passes_before_the_windows_are_known() {
        for windows in [
            vec![],
            vec![[250, 150, 0, 130], [250, 150, 130, 0], [250, 150, 130, -1]],
        ] {
            let guard = FrameGuard::default();
            guard.learn(SIZE, &windows);
            assert!(!guard.passes(&app_only()).await && guard.unknown() == Some(SIZE));
        }
        let guard = guard([800, 600]);
        assert!(!guard.passes(&app_only()).await && guard.unknown() == Some(SIZE) && guard.tripped().is_none());
        guard.learn([640, 480], &[WINDOW]);
        assert_eq!(guard.unknown(), Some(SIZE), "another size still waits");
        guard.learn(SIZE, &[WINDOW]);
        assert_eq!(guard.unknown(), None);
        assert!(guard.passes(&app_only()).await && !guard.passes(&whole_screen()).await);
    }

    #[tokio::test]
    async fn a_frame_nobody_can_read_does_not_pass() {
        let guard = guard(SIZE);
        let broken = Frame::new(*b"no image", SIZE[0], SIZE[1], 0.0);
        let mut mislabeled = whole_screen();
        (mislabeled.width, mislabeled.height) = (800, 600);
        guard.learn([800, 600], &[[0, 0, 800, 600]]);
        for frame in [broken, mislabeled] {
            assert!(!guard.passes(&frame).await);
            assert!(stays_inside(&frame, AROUND_IT).await.is_err());
        }
        assert!(guard.passes(&app_only()).await);
    }

    #[tokio::test(start_paused = true)]
    async fn frames_held_for_over_two_seconds_trip_it() {
        let guard = guard([800, 600]);
        assert!(!guard.passes(&app_only()).await);
        advance(Duration::from_millis(1500)).await;
        assert!(!guard.passes(&app_only()).await && guard.tripped().is_none());
        // No new frame is needed to notice.
        advance(Duration::from_millis(1000)).await;
        assert_eq!(guard.tripped().unwrap(), "frames held (unknown size) for over 2 s");
        guard.learn(SIZE, &[WINDOW]);
        assert!(!guard.passes(&app_only()).await, "too late");
    }

    #[tokio::test(start_paused = true)]
    async fn a_frame_that_passes_ends_the_wait() {
        let guard = guard([800, 600]);
        guard.passes(&app_only()).await;
        advance(Duration::from_millis(1500)).await;
        guard.learn(SIZE, &[WINDOW]);
        assert!(guard.passes(&app_only()).await);
        advance(Duration::from_millis(1500)).await;
        assert_eq!(guard.tripped(), None);
        let another = Frame::new(*b"any image", 640, 480, 0.0);
        assert!(!guard.passes(&another).await && guard.tripped().is_none(), "a new wait");
    }

    #[tokio::test(start_paused = true)]
    async fn windows_that_no_frame_followed_do_not_end_the_wait() {
        let guard = guard([800, 600]);
        guard.passes(&app_only()).await;
        guard.learn(SIZE, &[WINDOW]);
        advance(Duration::from_millis(2500)).await;
        assert!(guard.tripped().is_some());
        assert!(!guard.passes(&app_only()).await);
    }

    #[tokio::test]
    async fn a_box_drawn_by_hand_allows_a_little_more() {
        assert_eq!(stays_inside(&app_only(), AROUND_IT).await, Ok(()));
        let refused = stays_inside(&whole_screen(), AROUND_IT).await.unwrap_err();
        assert!(
            refused.starts_with("frame shows content outside the target app (2"),
            "{refused}"
        );
    }

    #[test]
    fn only_the_pixels_outside_count() {
        let white = |width, height| Picture {
            width,
            height,
            rgb: vec![0xff; width * height * 3],
        };
        for (windows, share) in [
            (vec![], 1.0),
            (vec![[0, 0, 1, 1]], 1.0),
            (vec![[-5, -5, 20, 20]], 0.0),
            // Next to, over and inside each other.
            (vec![[0, 0, 2, 4], [2, 0, 2, 4]], 0.0),
            (vec![[1, 1, 3, 3], [0, 0, 4, 2], [2, 2, 1, 1], [0, 2, 1, 2]], 0.0),
        ] {
            assert_eq!(share_lit(&white(4, 4), &windows), share, "{windows:?}");
        }
        let mut half = white(4, 4);
        half.rgb[..24].fill(0);
        assert_eq!(share_lit(&half, &[]), 0.5);
        assert_eq!(share_lit(&half, &[[0, 1, 4, 2]]), 0.5);
        assert_eq!(share_lit(&half, &[[0, 0, 4, 1], [0, 2, 1, 2]]), 6.0 / 10.0);
    }

    #[test]
    fn a_window_reaches_as_far_as_its_edge_bleeds_and_a_box_no_further() {
        let window = grown([20, 30, 10, 5]);
        let drawn = boxed([20, 30, 29, 34]);
        for at in 0..50 {
            // One lit pixel, left and right of them or above and below.
            for (x, y, near, inside) in [(at, 32, 14..=36, 20..=29), (25, at, 24..=41, 30..=34)] {
                let mut rgb = vec![0; 50 * 50 * 3];
                rgb[(y * 50 + x) * 3..][..3].fill(0xff);
                let picture = Picture {
                    width: 50,
                    height: 50,
                    rgb,
                };
                let shows = |window| share_lit(&picture, &[window]) > 0.0;
                assert_eq!(shows(window), !near.contains(&at), "{x},{y}");
                assert_eq!(shows(drawn), !inside.contains(&at), "{x},{y}");
            }
        }
    }

    #[test]
    fn dark_gray_is_not_lit() {
        for (rgb, lit) in [
            ([24, 24, 24], false),
            ([25, 25, 25], true),
            ([80, 0, 0], false),
            ([85, 0, 0], true),
            ([0, 0, 210], false),
            ([0, 0, 220], true),
        ] {
            assert_eq!(is_lit(&rgb), lit, "{rgb:?}");
        }
    }
}
