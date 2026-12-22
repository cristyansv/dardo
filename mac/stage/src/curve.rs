//! Lines on the screen: the bend of an arrow, a hand's smooth stroke, and
//! walking along it.

use std::f64::consts::PI;

use freefall_system::Point;

/// Between an arrow's line and each side of its head.
const HEAD: f64 = PI / 7.0;

/// Where a curve from `from` to `to` bends: to the side that is up the
/// screen, like the companion's flight. `share` of the way between them, and
/// never more than `most` points.
pub(crate) fn bend(from: Point, to: Point, share: f64, most: f64) -> Point {
    let middle = from.toward(to, 0.5);
    let far = from.distance(to);
    if far == 0.0 {
        return middle;
    }
    let (mut side_x, mut side_y) = ((to.y - from.y) / far, (from.x - to.x) / far);
    if side_y > 0.0 || (side_y == 0.0 && side_x > 0.0) {
        (side_x, side_y) = (-side_x, -side_y);
    }
    let lift = (far * share).min(most);
    middle.moved(side_x * lift, side_y * lift)
}

/// The back corners of an arrow's head, whose tip is at `tip` and which comes
/// from `from`.
pub(crate) fn head(from: Point, tip: Point, size: f64) -> [Point; 2] {
    let back = (from.y - tip.y).atan2(from.x - tip.x);
    [-HEAD, HEAD].map(|turn| tip.moved(size * (back + turn).cos(), size * (back + turn).sin()))
}

/// Through every point, with two control points before each: a hand has no
/// corners.
pub(crate) fn smooth(points: &[Point]) -> Vec<[Point; 3]> {
    let near = |i: usize| points[i.min(points.len() - 1)];
    (1..points.len())
        .map(|i| {
            let (before, from, to, after) = (near(i.saturating_sub(2)), near(i - 1), near(i), near(i + 1));
            [
                from.moved((to.x - before.x) / 6.0, (to.y - before.y) / 6.0),
                to.moved((from.x - after.x) / 6.0, (from.y - after.y) / 6.0),
                to,
            ]
        })
        .collect()
}

pub(crate) fn length(points: &[Point]) -> f64 {
    points.windows(2).map(|pair| pair[0].distance(pair[1])).sum()
}

/// The place at a share of the way along them, from 0 to 1.
pub(crate) fn along(points: &[Point], share: f64) -> Option<Point> {
    let mut left = length(points) * share.clamp(0.0, 1.0);
    for pair in points.windows(2) {
        let step = pair[0].distance(pair[1]);
        if left < step {
            return Some(pair[0].toward(pair[1], left / step));
        }
        left -= step;
    }
    points.last().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn a_curve_bends_up_the_screen_whichever_way_it_goes() {
        let there = bend(p(0.0, 100.0), p(200.0, 100.0), 0.2, 80.0);
        assert_eq!(there, p(100.0, 60.0));
        assert_eq!(bend(p(200.0, 100.0), p(0.0, 100.0), 0.2, 80.0), there);
        assert_eq!(
            bend(p(0.0, 100.0), p(1000.0, 100.0), 0.2, 80.0).y,
            20.0,
            "no more than so"
        );
        let down = bend(p(50.0, 0.0), p(50.0, 100.0), 0.2, 80.0);
        assert_eq!(down, p(30.0, 50.0), "one that goes down bends to a side");
        assert_eq!(bend(p(5.0, 5.0), p(5.0, 5.0), 0.2, 80.0), p(5.0, 5.0));
    }

    #[test]
    fn a_head_opens_backwards() {
        let [left, right] = head(p(0.0, 0.0), p(100.0, 0.0), 14.0);
        assert!(left.x < 100.0 && right.x == left.x);
        assert!((left.y + right.y).abs() < 1e-9 && left.y != right.y);
        assert!((left.distance(p(100.0, 0.0)) - 14.0).abs() < 1e-9);
    }

    #[test]
    fn a_smooth_stroke_goes_through_its_points() {
        let points = [p(0.0, 0.0), p(50.0, 40.0), p(100.0, 0.0)];
        let ends: Vec<Point> = smooth(&points).into_iter().map(|[_, _, end]| end).collect();
        assert_eq!(ends, points[1..]);
        let straight = smooth(&[p(0.0, 0.0), p(60.0, 0.0)]);
        assert_eq!(straight, [[p(10.0, 0.0), p(50.0, 0.0), p(60.0, 0.0)]]);
        assert!(smooth(&points[..1]).is_empty() && smooth(&[]).is_empty());
    }

    #[test]
    fn a_path_is_walked_by_its_length() {
        let corner = [p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0)];
        assert_eq!(length(&corner), 20.0);
        for (share, place) in [
            (-1.0, p(0.0, 0.0)),
            (0.25, p(5.0, 0.0)),
            (0.75, p(10.0, 5.0)),
            (1.0, p(10.0, 10.0)),
            (2.0, p(10.0, 10.0)),
        ] {
            assert_eq!(along(&corner, share), Some(place), "{share}");
        }
        assert_eq!(along(&[p(3.0, 4.0); 2], 0.5), Some(p(3.0, 4.0)), "of no length");
        assert_eq!(along(&[], 0.5), None);
    }
}
