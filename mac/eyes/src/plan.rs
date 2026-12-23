//! What a picture shows: a whole display, or only the windows of one app.

use std::collections::BTreeSet;

use dardo_system::{Display, Mapping, Rect, Window};

/// Points left around the windows of an app.
const MARGIN: f64 = 8.0;
/// Windows smaller than this many points are helpers nobody sees.
const SMALLEST: f64 = 8.0;
/// Less than this many points of a display show nothing of an app.
const NARROWEST: f64 = 16.0;

/// What the camera is pointed at.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct View {
    pub of: Subject,
    pub display: Display,
    /// The part of the display that is in the picture, and its pixels.
    pub mapping: Mapping,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Subject {
    /// All there is but Dardo's own windows, except these of them.
    Screen { but_show: BTreeSet<u32> },
    /// The windows of that process, and nothing else.
    App(i32),
}

impl View {
    pub fn of_screen(display: Display, but_show: BTreeSet<u32>, longest: u32) -> View {
        View {
            of: Subject::Screen { but_show },
            display,
            mapping: capture_mapping(display, display.area, longest),
        }
    }

    /// `None`: that display shows none of its windows.
    pub fn of_app(pid: i32, windows: &[Rect], display: Display, longest: u32) -> Option<View> {
        let area = around(windows, display)?;
        Some(View {
            of: Subject::App(pid),
            display,
            mapping: capture_mapping(display, area, longest),
        })
    }

    /// The same app where its windows are now. As it was when none of them is
    /// there to see: what they leave behind must not come into the picture.
    pub fn follow(&self, pid: i32, windows: &[Rect], displays: &[Display], longest: u32) -> View {
        let same = displays.iter().find(|display| display.id == self.display.id);
        let display = moved_to(self.display.id, windows, displays).or(same.copied());
        // Its display can be gone, and a window hang over the edge of another.
        let display = display.or_else(|| display_of(windows, displays));
        let view = display.and_then(|display| View::of_app(pid, windows, display, longest));
        view.unwrap_or_else(|| self.clone())
    }

    pub fn is_cropped(&self) -> bool {
        self.mapping.area != self.display.area
    }
}

/// ScreenCaptureKit can omit the last row or column of colour samples for
/// odd sizes in 4:2:0. Fit whole blocks of two by two to the same area.
fn capture_mapping(display: Display, area: Rect, longest: u32) -> Mapping {
    let mut picture = display.picture_of(area, longest);
    let even = |side: u32| (side & !1).max(2);
    picture.width = even(picture.width);
    picture.height = even(picture.height);
    picture
}

/// Of that very process, so not those of a second copy of the app; and not
/// its menus or its icon in the menu bar.
pub(crate) fn windows_of(pid: i32, windows: &[Window]) -> Vec<Rect> {
    let its_own = windows.iter().filter(|window| window.pid == pid && window.layer == 0);
    its_own.map(|window| window.area).collect()
}

/// The display with the middle of the front one of those windows.
pub(crate) fn display_of(windows: &[Rect], displays: &[Display]) -> Option<Display> {
    let middle = windows.first()?.center();
    displays.iter().find(|display| display.area.contains(middle)).copied()
}

/// The display that every window of an app went to. `None`: one of them is
/// still on the display shown, or they are spread out or on none.
pub(crate) fn moved_to(shown: u32, windows: &[Rect], displays: &[Display]) -> Option<Display> {
    let windows: Vec<_> = windows.iter().copied().filter(is_seen).collect();
    let stays = |display: &Display| windows.iter().any(|window| window.common(display.area).is_some());
    if windows.is_empty() || displays.iter().any(|display| display.id == shown && stays(display)) {
        return None;
    }
    let holds = |display: &&Display| windows.iter().all(|window| window.with(display.area) == display.area);
    let mut there = displays.iter().filter(holds);
    let display = there.next()?;
    there.next().is_none().then_some(*display)
}

fn is_seen(window: &Rect) -> bool {
    window.w >= SMALLEST && window.h >= SMALLEST
}

fn around(windows: &[Rect], display: Display) -> Option<Rect> {
    let all = windows.iter().copied().filter(is_seen).reduce(Rect::with)?;
    let all = all.grown(MARGIN);
    let (x, y) = (all.x.floor(), all.y.floor());
    let whole = Rect::new(x, y, all.right().ceil() - x, all.bottom().ceil() - y);
    let area = whole.common(display.area)?;
    (area.w >= NARROWEST && area.h >= NARROWEST).then_some(area)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Display = Display {
        id: 1,
        area: Rect::new(0.0, 0.0, 1512.0, 982.0),
        scale: 2.0,
    };
    const LEFT: Display = Display {
        id: 2,
        area: Rect::new(-1920.0, 0.0, 1920.0, 1080.0),
        scale: 1.0,
    };

    fn window(pid: i32, layer: i64, area: Rect) -> Window {
        Window {
            id: 1,
            pid,
            owner: "Fixture".into(),
            layer,
            area,
            alpha: 1.0,
        }
    }

    #[test]
    fn only_the_ordinary_windows_of_that_process_are_its_windows() {
        let area = Rect::new(10.0, 10.0, 300.0, 200.0);
        let same_app_other_process = window(777, 0, area);
        let menu_bar_item = window(501, 25, area);
        let others = [same_app_other_process, menu_bar_item];
        assert!(windows_of(501, &others).is_empty());
        let all = [&others[..], &[window(501, 0, area)]].concat();
        assert_eq!(windows_of(501, &all), [area]);
    }

    #[test]
    fn a_picture_of_an_app_is_cropped_to_its_windows() {
        let area = |windows: &[Rect]| Some(View::of_app(501, windows, LAPTOP, 1280)?.mapping.area);
        let one = Rect::new(1052.0, 670.0, 420.0, 272.0);
        assert_eq!(area(&[one]), Some(Rect::new(1044.0, 662.0, 436.0, 288.0)));
        let half_off = Rect::new(1300.0, 900.0, 400.0, 200.0);
        assert_eq!(area(&[half_off]), Some(Rect::new(1292.0, 892.0, 220.0, 90.0)));
        let two = [
            Rect::new(100.0, 100.0, 200.0, 100.0),
            Rect::new(400.0, 300.0, 100.0, 100.0),
            Rect::new(0.0, 0.0, 4.0, 4.0),
        ];
        assert_eq!(
            area(&two),
            Some(Rect::new(92.0, 92.0, 416.0, 316.0)),
            "the tiny one is left out"
        );
        let between_points = Rect::new(100.4, 100.4, 200.2, 100.0);
        assert_eq!(area(&[between_points]), Some(Rect::new(92.0, 92.0, 217.0, 117.0)));
        assert_eq!(area(&[]), None);
        assert_eq!(
            area(&[Rect::new(5000.0, 5000.0, 300.0, 300.0)]),
            None,
            "never the whole display instead"
        );
        assert_eq!(area(&[Rect::new(1511.0, 0.0, 300.0, 300.0)]), None, "a sliver");
    }

    #[test]
    fn the_pixels_of_a_crop_are_those_of_the_display() {
        let window = Rect::new(1052.0, 670.0, 420.0, 272.0);
        let view = View::of_app(501, &[window], LAPTOP, 1280).unwrap();
        assert_eq!((view.mapping.width, view.mapping.height), (872, 576));
        assert!(view.is_cropped());
        let place = view.mapping.on_screen(361.0, 220.0);
        assert!((place.x - 1224.75).abs() < 0.2 && (place.y - 772.25).abs() < 0.2);
        assert_eq!(view.mapping.in_picture(place), Some((361, 220)));
    }

    #[test]
    fn the_camera_gets_whole_two_by_two_blocks_without_losing_any_of_the_view() {
        let whole = View::of_screen(LAPTOP, BTreeSet::new(), 1280);
        assert_eq!((whole.mapping.width, whole.mapping.height), (1280, 830));
        assert!(!whole.is_cropped());

        let window = Rect::new(-1000.0, 100.0, 401.0, 301.0);
        let crop = View::of_app(501, &[window], LEFT, 1280).unwrap().mapping;
        assert_eq!(crop.area, Rect::new(-1008.0, 92.0, 417.0, 317.0));
        assert_eq!((crop.width, crop.height), (416, 316));
        let last = crop.on_screen(415.0, 315.0);
        assert_eq!(crop.in_picture(last), Some((415, 315)));
    }

    #[test]
    fn a_picture_goes_where_the_windows_of_its_app_go() {
        let view = |windows: &[Rect], display| View::of_app(501, windows, display, 1280).unwrap();
        let here = Rect::new(100.0, 100.0, 400.0, 300.0);
        let further = Rect::new(500.0, 100.0, 400.0, 300.0);
        let there = Rect::new(-900.0, 100.0, 400.0, 300.0);
        let shown = view(&[here], LAPTOP);
        let displays = [LAPTOP, LEFT];
        let goes_to = |windows: &[Rect]| shown.follow(501, windows, &displays, 1280);
        assert_eq!(goes_to(&[here]), shown);
        assert_eq!(goes_to(&[further]), view(&[further], LAPTOP));
        assert_eq!(goes_to(&[there]), view(&[there], LEFT));
        assert_eq!(goes_to(&[here, there]).display, LAPTOP, "some of it is still here");
        assert_eq!(goes_to(&[]), shown, "never more than before");
        assert_eq!(
            shown.follow(501, &[here], &[LEFT], 1280),
            shown,
            "its display went away, and it did not come to this one"
        );
        let too_far_left = Rect::new(-2000.0, 100.0, 400.0, 300.0);
        assert_eq!(goes_to(&[too_far_left]), shown);
        let alone = [LEFT];
        assert_eq!(
            shown.follow(501, &[too_far_left], &alone, 1280),
            view(&[too_far_left], LEFT)
        );
        let larger = Display { scale: 1.0, ..LAPTOP };
        assert_eq!(shown.follow(501, &[here], &[larger], 1280), view(&[here], larger));
    }

    #[test]
    fn an_app_is_looked_for_where_the_middle_of_its_front_window_is() {
        let displays = [LAPTOP, LEFT];
        let id = |windows: &[Rect]| display_of(windows, &displays).map(|display| display.id);
        let on_the_left = Rect::new(-500.0, 100.0, 600.0, 400.0);
        assert_eq!(id(&[on_the_left, Rect::new(10.0, 10.0, 300.0, 300.0)]), Some(2));
        assert_eq!(id(&[Rect::new(10.0, 10.0, 300.0, 300.0)]), Some(1));
        assert_eq!(id(&[Rect::new(9000.0, 0.0, 300.0, 300.0)]), None);
        assert_eq!(id(&[]), None);
    }

    #[test]
    fn an_app_moved_only_when_all_of_it_is_on_one_other_display() {
        let displays = [LAPTOP, LEFT];
        let moved = |windows: &[Rect]| moved_to(1, windows, &displays).map(|display| display.id);
        let here = Rect::new(100.0, 100.0, 400.0, 300.0);
        let there = Rect::new(-900.0, 100.0, 400.0, 300.0);
        assert_eq!(moved(&[there]), Some(2));
        assert_eq!(
            moved(&[there, Rect::new(5.0, 5.0, 2.0, 2.0)]),
            Some(2),
            "helpers do not count"
        );
        assert_eq!(moved(&[here]), None);
        assert_eq!(moved(&[]), None, "hidden is not moved");
        assert_eq!(moved(&[here, there]), None);
        assert_eq!(
            moved(&[Rect::new(-200.0, 100.0, 400.0, 300.0)]),
            None,
            "between the two"
        );
        assert_eq!(moved(&[Rect::new(5000.0, 5000.0, 400.0, 300.0)]), None);
        let too_far_left = Rect::new(-2000.0, 100.0, 400.0, 300.0);
        assert_eq!(moved(&[there, too_far_left]), None, "over the edge");
        assert_eq!(moved_to(9, &[], &[LEFT]), None);
        assert_eq!(moved_to(9, &[there], &displays).unwrap().id, 2, "its display went away");
        let mirrored = Display { id: 3, ..LEFT };
        assert_eq!(moved_to(1, &[there], &[LAPTOP, LEFT, mirrored]), None);
    }
}
