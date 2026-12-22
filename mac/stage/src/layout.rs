//! Where things go on the display: words beside what they are about, cards,
//! and what is around the companion. The painter and the click test share it,
//! so a click lands on what is there.

use freefall_system::{Point, Rect};

use crate::geometry::{Size, moved};
use crate::placing::edge;
use crate::shape::Shape;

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
/// What the companion says hangs from its tail, so far from its middle: what
/// it points at stays free.
const TO_CAPSULE: Size = Size::new(11.0, 10.0);
/// How high it is with a single line, and how round.
pub(crate) const LINE: f64 = 44.0;
pub(crate) const ROUND: f64 = LINE / 2.0;
/// From the companion's middle to that of the button, on the other side.
const TO_STOP: Size = Size::new(8.0, TO_CAPSULE.h + ROUND);
/// The room for the largest one. Where there is less it hangs the other way,
/// also when it is small: it does not jump when it grows.
const CAPSULE: Size = Size::new(450.0, 172.0);
/// How round the card of an answer is.
pub(crate) const CARD: f64 = 24.0;
/// Between a card and what it is about.
const CARD_GAP: f64 = 14.0;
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

/// The words of a drawing: beside it, for lists and forms run down and not
/// across.
pub(crate) fn label(shape: &Shape, size: Size, display: Rect) -> Rect {
    let area = match shape {
        Shape::Label(at) => size.at(at.x - size.w / 2.0, at.y),
        Shape::Text(at) => size.at(at.x, at.y - size.h / 2.0),
        Shape::Step(_, at) => {
            let left = size.at(at.x - BADGE / 2.0 - 6.0 - size.w, at.y - size.h / 2.0);
            let right = size.at(at.x + BADGE / 2.0 + 6.0, left.y);
            if left.x >= display.x + EDGE { left } else { right }
        }
        // At the tail, away from the head.
        Shape::Line(from, to) | Shape::Arrow { from, to, .. } => {
            let y = if from.y <= to.y {
                from.y - size.h - 8.0
            } else {
                from.y + 8.0
            };
            size.at(from.x - size.w / 2.0, y)
        }
        _ => beside(shape.bounds().unwrap_or_default(), size, display),
    };
    inside(area, display.grown(-EDGE))
}

fn beside(area: Rect, size: Size, display: Rect) -> Rect {
    let middle = area.center();
    let right = size.at(area.right() + 10.0, middle.y - size.h / 2.0);
    let below = size.at(middle.x - size.w / 2.0, area.bottom() + 8.0);
    if right.right() <= display.right() - EDGE {
        right
    } else if below.bottom() <= display.bottom() - EDGE {
        below
    } else {
        size.at(below.x, area.y - size.h - 8.0)
    }
}

/// A card beside what it is about, or in the corner when that is nothing in
/// particular. It stays inside of `room`.
pub(crate) fn card(size: Size, about: Option<Rect>, room: Rect) -> Rect {
    let Some(about) = about else {
        return size.at(room.right() - size.w, room.y);
    };
    let right = size.at(about.right() + CARD_GAP, about.y);
    let left = size.at(about.x - CARD_GAP - size.w, about.y);
    let below = size.at(about.x, about.bottom() + CARD_GAP);
    let fits = |place: &Rect| place.y >= room.y && place.x >= room.x && place.right() <= room.right();
    inside([right, left, below].into_iter().find(fits).unwrap_or(right), room)
}

/// From a card to what it is about. `None`: they are next to each other.
pub(crate) fn link(card: Rect, about: Rect) -> Option<(Point, Point)> {
    let from = edge(card, about.center());
    let to = edge(about.grown(4.0), from);
    (from.distance(to) > CARD_GAP).then_some((from, to))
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

/// To which side things hang from the companion: 1 is right, or down.
fn hangs(middle: Point, display: Rect) -> Size {
    let away = |is_free: bool| if is_free { 1.0 } else { -1.0 };
    let room = display.grown(-EDGE);
    Size::new(
        away(middle.x + TO_CAPSULE.w + CAPSULE.w <= room.right()),
        away(middle.y + TO_CAPSULE.h + CAPSULE.h <= room.bottom()),
    )
}

/// What the companion says or asks. It grows away from it.
pub(crate) fn capsule(size: Size, middle: Point, display: Rect) -> Rect {
    let to = hangs(middle, display);
    let from = |to: f64, gap: f64, long: f64| to * gap + (to - 1.0) / 2.0 * long;
    let (x, y) = (from(to.w, TO_CAPSULE.w, size.w), from(to.h, TO_CAPSULE.h, size.h));
    inside(size.at(middle.x + x, middle.y + y), display.grown(-EDGE))
}

/// The button that stops the agent: always at the same place by it.
pub(crate) fn stop(middle: Point, display: Rect) -> Rect {
    let to = hangs(middle, display);
    let at = middle.moved(-to.w * TO_STOP.w, to.h * TO_STOP.h);
    inside(Size::new(STOP, STOP).around(at), display.grown(-EDGE))
}

/// Whether the companion is at the left of what it says.
pub(crate) fn is_left(middle: Point, display: Rect) -> bool {
    hangs(middle, display).w > 0.0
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
            assert_eq!(label(&shape, WORDS, DISPLAY), WORDS.at(x, y), "{name}");
        }
    }

    #[test]
    fn words_stay_on_the_display() {
        let wide = Size::new(200.0, 22.0);
        let left = Shape::Label(Point::new(20.0, 975.0));
        assert_eq!(label(&left, wide, DISPLAY), wide.at(8.0, 952.0));
        let all = Shape::Box(DISPLAY);
        assert_eq!(label(&all, wide, DISPLAY), wide.at(656.0, 8.0));
    }

    #[test]
    fn a_card_stays_on_the_display() {
        let size = Size::new(380.0, 300.0);
        let room = Rect::new(16.0, 40.0, 1480.0, 926.0);
        let near = |x: f64, y: f64| Some(Rect::new(x, y, 50.0, 20.0));
        let cases = [
            ("about nothing: in the corner", None, (1116.0, 40.0)),
            ("right of it", near(100.0, 200.0), (164.0, 200.0)),
            ("left of it", near(1400.0, 200.0), (1006.0, 200.0)),
            ("at the bottom", near(100.0, 900.0), (164.0, 666.0)),
            (
                "under something wide",
                Some(Rect::new(50.0, 100.0, 1400.0, 20.0)),
                (50.0, 134.0),
            ),
            ("at the top", near(100.0, 0.0), (164.0, 40.0)),
        ];
        for (name, about, (x, y)) in cases {
            assert_eq!(card(size, about, room), size.at(x, y), "{name}");
        }
        let tall = Size::new(380.0, 2000.0);
        assert_eq!(card(tall, None, room).y, 40.0, "its top shows");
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
            (capsule(size(120.0), middle, DISPLAY), stop(middle, DISPLAY))
        };
        let (says, button) = place(500.0, 500.0);
        assert_eq!(says, size(120.0).at(511.0, 510.0));
        assert_eq!(button, Rect::new(479.0, 519.0, STOP, STOP));
        assert!(button.right() < says.x, "and they are side by side");
        assert_eq!(button.center().y, says.center().y);
        assert!(is_left(Point::new(500.0, 500.0), DISPLAY));

        let (says, button) = place(1400.0, 500.0);
        assert_eq!(says, size(120.0).at(1269.0, 510.0), "to the left");
        assert!(button.x > says.right() && !is_left(Point::new(1400.0, 500.0), DISPLAY));
        assert_eq!(place(500.0, 900.0).0, size(120.0).at(511.0, 846.0), "over it");
    }

    #[test]
    fn it_grows_away_from_the_companion_and_does_not_jump() {
        let middle = Point::new(1200.0, 900.0);
        for wide in [LINE, 200.0, 450.0] {
            let area = capsule(size(wide), middle, DISPLAY);
            assert_eq!((area.right(), area.bottom()), (1189.0, 890.0));
        }
        let narrow = Rect::new(0.0, 0.0, 420.0, 160.0);
        let area = capsule(size(300.0), Point::new(200.0, 60.0), narrow);
        assert!(area.x >= 8.0 && area.right() <= 412.0, "{area:?}");
    }

    fn size(wide: f64) -> Size {
        Size::new(wide, LINE)
    }
}
