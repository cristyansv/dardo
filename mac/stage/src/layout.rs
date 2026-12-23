//! Where things go on the display: words beside what they are about, cards,
//! and what is around the companion. The painter and the click test share it,
//! so a click lands on what is there.

use std::iter::once;

use freefall_system::{Point, Rect};

use crate::geometry::{Size, moved};
use crate::placing::edge;
use crate::shape::Shape;
use crate::taken::Taken;

/// Things side by side, each at half the height of the row.
pub(crate) struct Row {
    height: f64,
    end: f64,
}

/// Of a step's disc.
pub(crate) const BADGE: f64 = 26.0;
/// Of the button that takes a drawing away.
const CLOSE: f64 = 18.0;
/// Of the button that stops the agent.
pub(crate) const STOP: f64 = 26.0;
/// Of the sign that there is no internet, and how far it is from the
/// companion's middle to its own: in the corner that the dart leaves free.
pub(crate) const OFFLINE: f64 = 19.0;
const TO_OFFLINE: Size = Size::new(12.5, 16.5);
/// What the companion says hangs from its tail, so far from its middle: what
/// it points at stays free.
const TO_CAPSULE: Size = Size::new(11.0, 10.0);
/// How high it is with a single line, and how round.
pub(crate) const LINE: f64 = 44.0;
pub(crate) const ROUND: f64 = LINE / 2.0;
/// Before its words and after them, and the longest line of them.
pub(crate) const SIDE: f64 = 18.0;
pub(crate) const WIDEST: f64 = 400.0;
/// The button that stops the agent is on the other side, in the middle of the
/// first line. So far beyond the companion's middle it ends.
const BEYOND: f64 = 5.0;
/// The room for the longest text. Where there is less it hangs the other way,
/// also when it is short: it does not jump when it grows.
const CAPSULE: Size = Size::new(450.0, 172.0);
/// How round the card of an answer is, and that of a list.
pub(crate) const CARD: f64 = 24.0;
/// How wide both are.
pub(crate) const WIDE: f64 = 380.0;
/// Between them when one is under the other.
const BETWEEN: f64 = 12.0;
/// Between a note and what it is about. When that is farther away a line goes
/// there.
const NEAR: f64 = 14.0;
/// Between anything and the edge of the display.
const EDGE: f64 = 8.0;

impl Row {
    pub fn new(start: f64, height: f64) -> Row {
        Row { height, end: start }
    }

    pub fn put(&mut self, size: Size) -> Rect {
        let area = size.at(self.end, (self.height - size.h) / 2.0);
        self.end += size.w;
        area
    }

    pub fn skip(&mut self, gap: f64) {
        self.end += gap;
    }

    pub fn size(&self) -> Size {
        Size::new(self.end, self.height)
    }
}

/// Where the words of a drawing can go, the best place first: beside it, for
/// lists and forms run down and not across. `taken`: where others are.
pub(crate) fn label(shape: &Shape, size: Size, display: Rect, taken: &Taken) -> Vec<Rect> {
    let room = display.grown(-EDGE);
    // What it is about, and the places around that.
    let (about, places) = match shape {
        Shape::Label(at) => (None, vec![size.at(at.x - size.w / 2.0, at.y)]),
        Shape::Text(at) => (None, vec![size.at(at.x, at.y - size.h / 2.0)]),
        Shape::Step(_, at) => {
            let badge = Size::new(BADGE, BADGE).around(*at);
            let y = at.y - size.h / 2.0;
            let sides = [size.at(badge.x - 6.0 - size.w, y), size.at(badge.right() + 6.0, y)];
            (Some(badge), sides.into())
        }
        // At the tail, away from the head.
        Shape::Line(from, to) | Shape::Arrow { from, to, .. } => {
            let tail = Rect::at(*from).grown(8.0);
            let y = if from.y <= to.y { tail.y - size.h } else { tail.bottom() };
            let x = if from.x <= to.x { tail.x - size.w } else { tail.right() };
            let ends = [size.at(from.x - size.w / 2.0, y), size.at(x, from.y - size.h / 2.0)];
            (Some(tail), ends.into())
        }
        _ => {
            let area = shape.bounds().unwrap_or_default();
            let middle = size.around(area.center());
            let places = [
                size.at(area.right() + 10.0, middle.y),
                size.at(middle.x, area.bottom() + 8.0),
                size.at(middle.x, area.y - size.h - 8.0),
                size.at(area.x - 10.0 - size.w, middle.y),
            ];
            (Some(area), places.into())
        }
    };
    // Rather a little aside than over the words of another.
    let near = |first: &Rect| taken.aside(*first, about.unwrap_or(Rect::at(first.center())));
    let aside = places.first().map(near);
    let places = places.into_iter().chain(aside.into_iter().flatten());
    beside(places.map(|place| inside(place, room)).collect(), about)
}

/// Those that do not hide what they are about, if there are any.
fn beside(places: Vec<Rect>, about: Option<Rect>) -> Vec<Rect> {
    let is_free = |place: &Rect| about.is_none_or(|about| place.common(about).is_none());
    let free: Vec<Rect> = places.iter().copied().filter(is_free).collect();
    if free.is_empty() { places } else { free }
}

/// Where a note can go, the best place first: beside what it is about, and
/// never over that. All of them are inside of `room`.
pub(crate) fn note(size: Size, about: Rect, room: Rect, taken: &Taken) -> Vec<Rect> {
    let right = size.at(about.right() + NEAR, about.y);
    let places = [
        right,
        size.at(about.x - NEAR - size.w, about.y),
        size.at(about.x, about.bottom() + NEAR),
        size.at(about.x, about.y - NEAR - size.h),
    ];
    let places = places.into_iter().chain(taken.aside(right, about));
    let places = places.map(|place| inside(place, room)).chain(corners(size, room));
    beside(places.collect(), Some(about.grown(1.0)))
}

/// Where a card can be on a display: under the menus.
pub(crate) fn room(display: Rect) -> Rect {
    let room = display.grown(-16.0);
    Rect::new(room.x, room.y + 24.0, room.w, room.h - 24.0)
}

/// Where a card can go on a display. The user looks for it in the first corner,
/// or below the list of what the agent does when that is there. The others are
/// for when it would hide something.
pub(crate) fn places(size: Size, display: Rect, list: Option<Rect>) -> impl Iterator<Item = Rect> {
    let room = room(display);
    let below = list.map(|list| size.at(list.right() - size.w, list.bottom() + BETWEEN));
    let below = below.filter(|place| place.bottom() <= room.bottom());
    let [first, others @ ..] = corners(size, room);
    let places = once(first).chain(below).chain(others);
    // A window is on whole points.
    places.map(move |place| size.at(place.x.round(), place.y.round()))
}

/// Of a room, the ones at the top first.
pub(crate) fn corners(size: Size, room: Rect) -> [Rect; 4] {
    let (left, top) = (room.x, room.y);
    let (right, bottom) = (room.right() - size.w, room.bottom() - size.h);
    let corners = [(right, top), (left, top), (right, bottom), (left, bottom)];
    corners.map(|(x, y)| inside(size.at(x, y), room))
}

/// From a card to what it is about. `None`: they are next to each other.
pub(crate) fn link(card: Rect, about: Rect) -> Option<(Point, Point)> {
    let from = edge(card, about.center());
    let to = edge(about.grown(4.0), from);
    (from.distance(to) > NEAR).then_some((from, to))
}

/// The button that takes a drawing away. The pointer finds it at its corner.
pub(crate) fn close(shape: &Shape) -> Rect {
    let corner = match shape {
        Shape::Line(tail, _) | Shape::Arrow { from: tail, .. } => *tail,
        Shape::Step(_, at) | Shape::Label(at) | Shape::Text(at) => at.moved(14.0, -14.0),
        _ => {
            let area = shape.bounds().unwrap_or_default();
            Point::new(area.right(), area.y)
        }
    };
    Size::new(CLOSE, CLOSE).around(corner)
}

/// To which side things hang from the companion: 1 is right, or down. Where
/// neither side has the room, to that with more of it. `zoom`: how much larger
/// than usual they are.
fn hangs(middle: Point, display: Rect, zoom: f64) -> Size {
    let room = display.grown(-EDGE);
    let needs = CAPSULE.times(zoom);
    let away = |before: f64, after: f64, needs: f64| if after >= needs.min(before) { 1.0 } else { -1.0 };
    Size::new(
        away(
            middle.x - TO_CAPSULE.w - room.x,
            room.right() - middle.x - TO_CAPSULE.w,
            needs.w,
        ),
        away(
            middle.y - TO_CAPSULE.h - room.y,
            room.bottom() - middle.y - TO_CAPSULE.h,
            needs.h,
        ),
    )
}

/// What the companion says or asks. It grows away from it.
pub(crate) fn capsule(size: Size, middle: Point, display: Rect, zoom: f64) -> Rect {
    let to = hangs(middle, display, zoom);
    let from = |to: f64, gap: f64, long: f64| to * gap + (to - 1.0) / 2.0 * long;
    let (x, y) = (from(to.w, TO_CAPSULE.w, size.w), from(to.h, TO_CAPSULE.h, size.h));
    inside(size.at(middle.x + x, middle.y + y), display.grown(-EDGE))
}

/// The button that stops the agent: always at the same place by it.
pub(crate) fn stop(middle: Point, display: Rect, zoom: f64) -> Rect {
    let to = hangs(middle, display, zoom);
    let size = Size::new(STOP, STOP).times(zoom);
    let away = Size::new(size.w / 2.0 - BEYOND, TO_CAPSULE.h + ROUND * zoom);
    let at = middle.moved(-to.w * away.w, to.h * away.h);
    inside(size.around(at), display.grown(-EDGE))
}

/// The sign that there is no internet: over the companion, or under it where
/// what it says is over it. The dart does not grow with the words, and
/// neither does this.
pub(crate) fn offline(middle: Point, display: Rect, zoom: f64) -> Rect {
    let to = hangs(middle, display, zoom);
    let at = middle.moved(TO_OFFLINE.w, -to.h * TO_OFFLINE.h);
    inside(Size::new(OFFLINE, OFFLINE).around(at), display)
}

/// Whether the companion is at the left of what it says.
pub(crate) fn is_left(middle: Point, display: Rect, zoom: f64) -> bool {
    hangs(middle, display, zoom).w > 0.0
}

/// Its top left corner shows even when it is larger than the room.
fn inside(area: Rect, room: Rect) -> Rect {
    let x = area.x.min(room.right() - area.w).max(room.x);
    let y = area.y.min(room.bottom() - area.h).max(room.y);
    moved(area, x - area.x, y - area.y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::Tool;

    const DISPLAY: Rect = Rect::new(0.0, 0.0, 1512.0, 982.0);
    const WORDS: Size = Size::new(60.0, 22.0);

    #[test]
    fn a_row_puts_things_side_by_side() {
        let mut row = Row::new(10.0, 26.0);
        assert_eq!(row.put(Size::new(6.0, 6.0)), Rect::new(10.0, 10.0, 6.0, 6.0));
        row.skip(7.0);
        assert_eq!(row.put(Size::new(18.0, 18.0)), Rect::new(23.0, 4.0, 18.0, 18.0));
        row.skip(4.0);
        assert_eq!(row.size(), Size::new(45.0, 26.0));
    }

    #[test]
    fn words_go_where_they_cover_the_least() {
        let point = Point::new;
        let on = |x: f64, y: f64| Shape::Box(Rect::new(x, y, 100.0, 40.0));
        let cases = [
            ("beside a box", on(200.0, 300.0), (310.0, 309.0)),
            ("under it at the right edge", on(1400.0, 300.0), (1420.0, 348.0)),
            ("over it in the corner", on(1400.0, 930.0), (1420.0, 900.0)),
            (
                "beside what a hand drew",
                Shape::Ink(Tool::Pen, vec![point(10.0, 100.0), point(60.0, 140.0)]),
                (70.0, 109.0),
            ),
            (
                "over the tail of a line down",
                Shape::Line(point(200.0, 100.0), point(400.0, 300.0)),
                (170.0, 70.0),
            ),
            (
                "under the tail of one up",
                Shape::Line(point(200.0, 300.0), point(400.0, 100.0)),
                (170.0, 308.0),
            ),
            ("left of a step", Shape::Step(1, point(200.0, 100.0)), (121.0, 89.0)),
            (
                "right of one at the edge",
                Shape::Step(1, point(60.0, 100.0)),
                (79.0, 89.0),
            ),
            ("at its own place", Shape::Label(point(200.0, 100.0)), (170.0, 100.0)),
            ("alone", Shape::Text(point(200.0, 100.0)), (200.0, 89.0)),
        ];
        for (name, shape, (x, y)) in cases {
            assert_eq!(alone(&shape, WORDS), WORDS.at(x, y), "{name}");
        }
    }

    /// Where the words go while nothing else is there.
    fn alone(shape: &Shape, size: Size) -> Rect {
        label(shape, size, DISPLAY, &Taken::default())[0]
    }

    #[test]
    fn words_leave_room_between_them() {
        let point = Point::new;
        let on = |x: f64, y: f64| Shape::Box(Rect::new(x, y, 100.0, 40.0));
        let arrow = Shape::Arrow {
            from: point(340.0, 340.0),
            to: point(500.0, 500.0),
            straight: true,
        };
        let cases = [
            ("under it, where its right is taken", on(200.0, 300.0), (220.0, 348.0)),
            ("a little aside", arrow, (374.0, 310.0)),
            (
                "on the other side of a step",
                Shape::Step(1, point(400.0, 320.0)),
                (419.0, 309.0),
            ),
            ("under the other", Shape::Label(point(340.0, 312.0)), (310.0, 335.0)),
            ("where it was", on(600.0, 300.0), (710.0, 309.0)),
        ];
        for (name, shape, (x, y)) in cases {
            // The words of a box at 200, 300.
            let taken = Taken {
                words: vec![WORDS.at(310.0, 309.0)],
                ..Taken::default()
            };
            let place = taken.best(label(&shape, WORDS, DISPLAY, &taken)).unwrap();
            assert_eq!(place, WORDS.at(x, y), "{name}");
            assert_eq!(taken.hidden_by(place), 0.0, "{name}");
        }
    }

    #[test]
    fn words_stay_on_the_display() {
        let wide = Size::new(200.0, 22.0);
        let left = Shape::Label(Point::new(20.0, 975.0));
        assert_eq!(alone(&left, wide), wide.at(8.0, 952.0));
        let all = alone(&Shape::Box(DISPLAY), wide);
        assert_eq!(all, wide.at(1304.0, 480.0), "it is around all there is");
    }

    #[test]
    fn a_note_stays_on_the_display() {
        let size = Size::new(380.0, 300.0);
        let room = Rect::new(16.0, 40.0, 1480.0, 926.0);
        let near = |x: f64, y: f64| Rect::new(x, y, 50.0, 20.0);
        let cases = [
            ("right of it", near(100.0, 200.0), (164.0, 200.0)),
            ("left of it", near(1400.0, 200.0), (1006.0, 200.0)),
            ("at the bottom", near(100.0, 900.0), (164.0, 666.0)),
            (
                "under something wide",
                Rect::new(50.0, 100.0, 1400.0, 20.0),
                (50.0, 134.0),
            ),
            ("at the top", near(100.0, 0.0), (164.0, 40.0)),
        ];
        for (name, about, (x, y)) in cases {
            let places = note(size, about, room, &Taken::default());
            assert_eq!(places[0], size.at(x, y), "{name}");
        }
        let all = note(size, DISPLAY, room, &Taken::default())[0];
        assert_eq!(all, size.at(1116.0, 40.0), "about all there is");
    }

    #[test]
    fn a_note_hides_neither_what_it_is_about_nor_the_words_there() {
        let size = Size::new(380.0, 300.0);
        let room = Rect::new(16.0, 40.0, 1480.0, 926.0);
        let about = Rect::new(600.0, 400.0, 100.0, 40.0);
        let place = |words: &[Rect]| {
            let taken = Taken {
                words: words.to_vec(),
                ..Taken::default()
            };
            let place = taken.best(note(size, about, room, &taken)).unwrap();
            assert_eq!((taken.hidden_by(place), place.common(about)), (0.0, None));
            (place.x, place.y)
        };
        let words = |x: f64, y: f64| WORDS.at(x, y);
        let [right, left, below] = [words(710.0, 409.0), words(500.0, 409.0), words(620.0, 460.0)];
        assert_eq!(place(&[]), (714.0, 400.0));
        assert_eq!(place(&[right]), (206.0, 400.0), "on the other side");
        assert_eq!(place(&[right, left]), (600.0, 454.0));
        assert_eq!(place(&[right, left, below]), (600.0, 86.0));
        let all = [right, left, below, words(620.0, 200.0)];
        assert_eq!(place(&all), (714.0, 105.0), "a little aside");
    }

    #[test]
    fn an_answer_goes_below_a_list() {
        let (size, display) = (Size::new(380.0, 100.0), Rect::new(0.0, 0.0, 1000.0, 600.0));
        let list = |high: f64| Rect::new(604.0, 40.0, 380.0, high);
        let ys = |list| {
            places(size, display, list)
                .map(|place| (place.x, place.y))
                .collect::<Vec<_>>()
        };
        assert_eq!(ys(None), [(604.0, 40.0), (16.0, 40.0), (604.0, 484.0), (16.0, 484.0)]);
        assert_eq!(ys(Some(list(200.0)))[1], (604.0, 252.0));
        assert_eq!(ys(Some(list(440.0))), ys(None), "there is no room for it");
    }

    #[test]
    fn a_card_has_its_corner() {
        let size = Size::new(380.0, 300.0);
        let room = Rect::new(16.0, 40.0, 1480.0, 926.0);
        let places = corners(size, room).map(|place| (place.x, place.y));
        assert_eq!(places, [(1116.0, 40.0), (16.0, 40.0), (1116.0, 666.0), (16.0, 666.0)]);
        let tall = Size::new(380.0, 2000.0);
        assert_eq!(corners(tall, room)[0].y, 40.0, "its top shows");
    }

    #[test]
    fn a_card_is_tied_to_what_it_is_about() {
        let about = Rect::new(100.0, 100.0, 100.0, 40.0);
        let (from, to) = link(Rect::new(300.0, 100.0, 100.0, 40.0), about).unwrap();
        assert_eq!((from, to), (Point::new(300.0, 120.0), Point::new(204.0, 120.0)));
        for x in [213.0, 214.0, 215.0] {
            let beside = Rect::new(x, 100.0, 100.0, 40.0);
            assert_eq!(link(beside, about), None, "it is right beside it");
        }
    }

    #[test]
    fn the_close_button_is_at_the_corner() {
        let middle = |shape: Shape| close(&shape).center();
        assert_eq!(
            middle(Shape::Box(Rect::new(10.0, 20.0, 30.0, 40.0))),
            Point::new(40.0, 20.0)
        );
        let (tail, head) = (Point::new(10.0, 20.0), Point::new(90.0, 90.0));
        assert_eq!(middle(Shape::Line(tail, head)), tail);
        assert_eq!(middle(Shape::Step(1, tail)), Point::new(24.0, 6.0));
    }

    #[test]
    fn what_the_companion_says_leaves_free_what_it_points_at() {
        let place = |x: f64, y: f64| {
            let middle = Point::new(x, y);
            (capsule(size(120.0), middle, DISPLAY, 1.0), stop(middle, DISPLAY, 1.0))
        };
        let (says, button) = place(500.0, 500.0);
        assert_eq!(says, size(120.0).at(511.0, 510.0));
        assert_eq!(button, Rect::new(479.0, 519.0, STOP, STOP));
        assert!(button.right() < says.x, "and they are side by side");
        assert_eq!(button.center().y, says.center().y);
        assert!(is_left(Point::new(500.0, 500.0), DISPLAY, 1.0));

        let (says, button) = place(1400.0, 500.0);
        assert_eq!(says, size(120.0).at(1269.0, 510.0), "to the left");
        assert!(button.x > says.right() && !is_left(Point::new(1400.0, 500.0), DISPLAY, 1.0));
        assert_eq!(place(500.0, 900.0).0, size(120.0).at(511.0, 846.0), "over it");
    }

    #[test]
    fn the_sign_without_internet_is_where_nothing_is_said() {
        let place = |x: f64, y: f64| offline(Point::new(x, y), DISPLAY, 1.0);
        assert_eq!(place(500.0, 500.0), Rect::new(503.0, 474.0, OFFLINE, OFFLINE));
        assert_eq!(
            place(500.0, 900.0),
            Rect::new(503.0, 907.0, OFFLINE, OFFLINE),
            "under it"
        );
        assert_eq!(place(1508.0, 14.0).x, 1493.0, "all of it shows");
        assert_eq!(place(1508.0, 14.0).y, 0.0);
    }

    #[test]
    fn it_grows_away_from_the_companion_and_does_not_jump() {
        let middle = Point::new(1200.0, 900.0);
        for wide in [LINE, 200.0, 450.0] {
            let area = capsule(size(wide), middle, DISPLAY, 1.0);
            assert_eq!((area.right(), area.bottom()), (1189.0, 890.0));
        }
        let narrow = Rect::new(0.0, 0.0, 420.0, 160.0);
        let area = capsule(size(300.0), Point::new(200.0, 60.0), narrow, 1.0);
        assert!(area.x >= 8.0 && area.right() <= 412.0, "{area:?}");
    }

    #[test]
    fn what_is_larger_fits_on_a_small_display_too() {
        // The smallest one that a Mac has.
        let small = Rect::new(0.0, 0.0, 1024.0, 640.0);
        for (display, zoom) in [(DISPLAY, 1.25), (DISPLAY, 1.5), (small, 1.0), (small, 1.5)] {
            let room = display.grown(-EDGE);
            for n in 0..81 {
                let [x, y] = [n % 9, n / 9].map(|n| f64::from(n) / 8.0);
                let middle = Point::new(60.0 + x * (display.w - 120.0), 60.0 + y * (display.h - 120.0));
                let there = |size: Size| capsule(size.times(zoom), middle, display, zoom);
                let (line, most, button) = (there(size(120.0)), there(CAPSULE), stop(middle, display, zoom));
                for area in [line, most, button] {
                    assert_eq!(room.with(area), room, "{zoom} at {middle:?}");
                }
                assert_eq!(button.common(line), None, "{zoom} at {middle:?}");
                let sign = offline(middle, display, zoom);
                for area in [line, most, button] {
                    assert_eq!(sign.common(area), None, "{zoom} at {middle:?}");
                }
                assert!((button.center().y - line.center().y).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn it_goes_where_there_is_more_room() {
        let small = Rect::new(0.0, 0.0, 1024.0, 640.0);
        assert!(is_left(Point::new(500.0, 300.0), small, 1.5));
        assert!(!is_left(Point::new(524.0, 300.0), small, 1.5));
    }

    fn size(wide: f64) -> Size {
        Size::new(wide, LINE)
    }
}
