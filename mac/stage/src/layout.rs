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

/// Where the companion speaks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Balloon {
    /// Without its tail.
    pub area: Rect,
    /// Where the tail ends: at the companion.
    pub tail: Point,
}

/// Of a step's disc.
pub(crate) const BADGE: f64 = 26.0;
/// Of the button that takes a drawing away.
const CLOSE: f64 = 18.0;
/// Between the companion's middle and the middle of its pill.
const TO_PILL: f64 = 37.0;
/// Between the companion's middle and its bubble, whose tail fills half.
const TO_BUBBLE: f64 = 24.0;
const TAIL: f64 = 8.0;
/// How wide the tail is at the bubble, and how round the bubble is.
pub(crate) const TAIL_BASE: f64 = 10.0;
pub(crate) const ROUND: f64 = 12.0;
/// The widest that a bubble gets with its tail, and the room it keeps.
const BUBBLE: f64 = 264.0;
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
    (from.distance(to) > 12.0).then_some((from, to))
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

/// The companion's pill: under its middle, and over it where there is no room.
pub(crate) fn pill(size: Size, middle: Point, display: Rect) -> Rect {
    let room = display.grown(-EDGE);
    let below = size.around(middle.moved(0.0, TO_PILL));
    let above = size.around(middle.moved(0.0, -TO_PILL));
    inside(if below.bottom() <= room.bottom() { below } else { above }, room)
}

pub(crate) fn balloon(size: Size, middle: Point, display: Rect) -> Balloon {
    let side = if middle.x + BUBBLE > display.right() { -1.0 } else { 1.0 };
    let area = size.around(middle.moved(side * (TO_BUBBLE + size.w / 2.0), 0.0));
    let area = inside(area, display.grown(-EDGE));
    // The tail leaves from where the side is straight.
    let corner = (size.h / 2.0).min(ROUND + TAIL_BASE / 2.0);
    // On one line both limits are its middle, and rounding can turn them
    // around, where `clamp` panics.
    let y = middle.y.min(area.bottom() - corner).max(area.y + corner);
    Balloon {
        area,
        tail: Point::new(middle.x + side * (TO_BUBBLE - TAIL), y),
    }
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
        assert_eq!(
            link(Rect::new(214.0, 100.0, 100.0, 40.0), about),
            None,
            "it is right beside it"
        );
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
    fn the_pill_is_under_the_companion_and_on_the_display() {
        let size = Size::new(100.0, 26.0);
        let place = |x: f64, y: f64| pill(size, Point::new(x, y), DISPLAY);
        assert_eq!(place(500.0, 500.0), size.at(450.0, 524.0));
        assert_eq!(place(1500.0, 500.0), size.at(1404.0, 524.0));
        assert_eq!(place(500.0, 960.0), size.at(450.0, 910.0), "over it");
    }

    #[test]
    fn the_bubble_is_beside_the_companion() {
        let size = Size::new(120.0, 34.0);
        let place = |x: f64, y: f64| balloon(size, Point::new(x, y), DISPLAY);
        let right = Balloon {
            area: size.at(524.0, 483.0),
            tail: Point::new(516.0, 500.0),
        };
        assert_eq!(place(500.0, 500.0), right);
        let left = Balloon {
            area: size.at(1256.0, 483.0),
            tail: Point::new(1384.0, 500.0),
        };
        assert_eq!(place(1400.0, 500.0), left);
        assert_eq!(place(500.0, 10.0).area, size.at(524.0, 8.0));
        assert_eq!(place(500.0, 2.0).tail.y, 25.0, "it does not leave the bubble");
    }

    #[test]
    fn a_bubble_of_one_line_goes_anywhere() {
        for n in 0..1000 {
            let y = 20.0 + f64::from(n) * 0.9;
            let Balloon { area, tail } = balloon(Size::new(120.0, 34.0), Point::new(500.0, y), DISPLAY);
            assert!((tail.y - area.center().y).abs() < 1e-6, "{y}");
        }
    }
}
