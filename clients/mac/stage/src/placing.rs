//! Where what a line draws goes, in points of the screens. The line has been
//! checked by who read it.

use freefall_lines::Command;
use freefall_lines::draw::base_verb;
use freefall_system::{Mapping, Point, Rect};
use serde_json::Value;

use crate::shape::{Shape, Tool};

/// How far from an element an arrow to it begins, across and down.
const REACH: (f64, f64) = (90.0, 54.0);

/// What the numbers of a line are about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Ground {
    Picture(Mapping),
    /// `display` is the area of the one it is on.
    Element {
        area: Rect,
        display: Rect,
    },
    /// Nobody knows.
    Nowhere,
}

/// `None`: it draws nothing there, such as a line on an element.
pub(crate) fn shape(line: &Command, ground: Ground) -> Option<Shape> {
    match ground {
        Ground::Picture(picture) => in_picture(line, picture),
        Ground::Element { area, display } => around_element(line, area, display),
        Ground::Nowhere => (line.verb == "answer" && line.point().is_none()).then_some(Shape::Answer(None)),
    }
}

fn in_picture(line: &Command, picture: Mapping) -> Option<Shape> {
    let at = |x: &str, y: &str| picture.on_screen(line.int(x) as f64, line.int(y) as f64);
    let point = at("x", "y");
    Some(match base_verb(&line.verb) {
        "box" | "highlight" => Shape::Box(area(line, picture)?),
        "ellipse" => Shape::Oval(area(line, picture)?),
        "circle" => {
            let radius = line.int("r") as f64 * pixel(picture).w;
            Shape::Oval(Rect::at(point).grown(radius))
        }
        "line" => Shape::Line(at("x1", "y1"), at("x2", "y2")),
        "arrow" => Shape::Arrow {
            from: at("x1", "y1"),
            to: at("x2", "y2"),
            straight: is_straight(line),
        },
        "stroke" => Shape::Ink(Tool::Stroke, points(line, "pts", picture, (0.0, 0.0), |_, point| point)),
        verb @ ("pen" | "marker") => {
            let tool = if verb == "pen" { Tool::Pen } else { Tool::Marker };
            let start = (line.int("x") as f64, line.int("y") as f64);
            let mut path = vec![point];
            path.extend(points(line, "moves", picture, start, |from, by| {
                (from.0 + by.0, from.1 + by.1)
            }));
            Shape::Ink(tool, path)
        }
        "step" => Shape::Step(number(line), point),
        "label" => Shape::Label(point),
        "text" => Shape::Text(point),
        "card" => Shape::Note(Rect::at(point)),
        "answer" => Shape::Answer(line.point().map(|_| Rect::at(point))),
        _ => return None,
    })
}

fn around_element(line: &Command, area: Rect, display: Rect) -> Option<Shape> {
    let center = area.center();
    Some(match base_verb(&line.verb) {
        "box" | "highlight" => Shape::Box(area.grown(4.0)),
        "ellipse" => Shape::Oval(Rect::new(area.x - 10.0, area.y - 8.0, area.w + 20.0, area.h + 16.0)),
        "circle" => Shape::Oval(Rect::at(center).grown(area.w.hypot(area.h) / 2.0 + 4.0)),
        "arrow" => {
            let from = outside(area, display);
            Shape::Arrow {
                from,
                to: edge(area.grown(6.0), from),
                straight: is_straight(line),
            }
        }
        "step" => Shape::Step(number(line), Point::new(area.x - 4.0, center.y)),
        "label" => Shape::Label(Point::new(center.x, area.bottom() + 6.0)),
        "card" => Shape::Note(area),
        "answer" => Shape::Answer(Some(area)),
        _ => return None,
    })
}

/// The part of the screens under `x y w h` of a line.
pub(crate) fn area(line: &Command, picture: Mapping) -> Option<Rect> {
    if !line.args.contains_key("w") {
        return None;
    }
    let middle = picture.on_screen(line.int("x") as f64, line.int("y") as f64);
    let pixel = pixel(picture);
    Some(Rect::new(
        middle.x - pixel.w / 2.0,
        middle.y - pixel.h / 2.0,
        line.int("w") as f64 * pixel.w,
        line.int("h") as f64 * pixel.h,
    ))
}

/// Where the way from `from` to the middle of an area enters it.
pub(crate) fn edge(area: Rect, from: Point) -> Point {
    let center = area.center();
    let (dx, dy) = ((from.x - center.x).abs(), (from.y - center.y).abs());
    // A share of nothing is no limit: dividing by zero gives infinity.
    let share = (area.w / 2.0 / dx).min(area.h / 2.0 / dy).min(1.0);
    center.toward(from, share)
}

/// Where an arrow to an element begins: up and left of it, or at the first
/// other corner with room on the display.
fn outside(area: Rect, display: Rect) -> Point {
    let (left, right) = (area.x - REACH.0, area.right() + REACH.0);
    let (over, under) = (area.y - REACH.1, area.bottom() + REACH.1);
    let corners = [(left, over), (right, over), (left, under), (right, under)].map(|(x, y)| Point::new(x, y));
    let room = display.grown(-12.0);
    corners
        .into_iter()
        .find(|corner| room.contains(*corner))
        .unwrap_or(corners[0])
}

/// Of one pixel, in points.
fn pixel(picture: Mapping) -> Rect {
    let (w, h) = (f64::from(picture.width), f64::from(picture.height));
    Rect::new(0.0, 0.0, picture.area.w / w, picture.area.h / h)
}

/// Pairs of numbers as places: `next` gives each one from the one before.
fn points(
    line: &Command,
    name: &str,
    picture: Mapping,
    start: (f64, f64),
    next: impl Fn((f64, f64), (f64, f64)) -> (f64, f64),
) -> Vec<Point> {
    let pairs = line.args.get(name).and_then(Value::as_array).into_iter().flatten();
    let pairs = pairs.filter_map(|pair| Some((pair.get(0)?.as_f64()?, pair.get(1)?.as_f64()?)));
    pairs
        .scan(start, |at, pair| {
            *at = next(*at, pair);
            Some(picture.on_screen(at.0, at.1))
        })
        .collect()
}

fn number(line: &Command) -> u8 {
    u8::try_from(line.int("n")).unwrap_or(1)
}

fn is_straight(line: &Command) -> bool {
    line.args.get("straight").and_then(Value::as_bool).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use freefall_system::Display;

    use super::*;
    use crate::testing::{line, line_on};

    const MAIN: Rect = Rect::new(0.0, 0.0, 1512.0, 982.0);

    fn on(text: &str, area: Rect) -> Shape {
        shape(&line_on(text), Ground::Element { area, display: MAIN }).unwrap()
    }

    #[test]
    fn a_picture_of_another_display_lands_on_it() {
        let above = Display {
            id: 3,
            area: Rect::new(200.0, -1440.0, 2560.0, 1440.0),
            scale: 2.0,
        };
        let picture = Ground::Picture(above.picture_of(above.area, 1280));
        let place = |text: &str| shape(&line(text), picture).unwrap();

        let near =
            |a: Rect, b: Rect| (a.x - b.x).abs() + (a.y - b.y).abs() + (a.w - b.w).abs() + (a.h - b.h).abs() < 0.3;
        let Shape::Box(area) = place("box 0 0 640 360") else {
            panic!()
        };
        assert!(
            near(area, Rect::new(200.0, -1440.0, 1280.0, 720.0)),
            "points, not pixels: {area:?}"
        );
        let Shape::Oval(area) = place("circle 640 360 100") else {
            panic!()
        };
        assert!(near(area, Rect::new(1281.0, -919.0, 400.0, 400.0)), "{area:?}");
        let Shape::Ink(Tool::Pen, points) = place("pen 10 10 100 0 0 50") else {
            panic!()
        };
        assert_eq!(
            points,
            [(221.0, -1419.0), (421.0, -1419.0), (421.0, -1319.0)].map(|(x, y)| Point::new(x, y))
        );
    }

    #[test]
    fn every_line_has_its_shape() {
        let picture = Ground::Picture(Mapping {
            width: 1000,
            height: 500,
            display: 1,
            area: Rect::new(100.0, 50.0, 500.0, 250.0),
        });
        let (a, b) = (Point::new(105.3, 60.3), Point::new(155.3, 85.3));
        let area = Rect::new(105.05, 60.05, 50.0, 25.0);
        for (text, expected) in [
            ("box 10 20 100 50", Shape::Box(area)),
            ("highlight 10 20 100 50", Shape::Box(area)),
            ("ellipse 10 20 100 50", Shape::Oval(area)),
            ("line 10 20 110 70", Shape::Line(a, b)),
            (
                "arrow 10 20 110 70",
                Shape::Arrow {
                    from: a,
                    to: b,
                    straight: false,
                },
            ),
            (
                "arrow 10 20 110 70 straight",
                Shape::Arrow {
                    from: a,
                    to: b,
                    straight: true,
                },
            ),
            ("stroke 10 20 110 70", Shape::Ink(Tool::Stroke, vec![a, b])),
            ("marker 10 20 100 50", Shape::Ink(Tool::Marker, vec![a, b])),
            ("step 7 10 20", Shape::Step(7, a)),
            ("label 10 20 \"x\"", Shape::Label(a)),
            ("text 10 20 \"x\"", Shape::Text(a)),
            ("card 10 20 \"x\"", Shape::Note(Rect::at(a))),
            ("answer 10 20 \"x\"", Shape::Answer(Some(Rect::at(a)))),
            ("answer \"x\"", Shape::Answer(None)),
        ] {
            assert_eq!(shape(&line(text), picture), Some(expected), "{text}");
        }
        for text in ["clear", "point 10 20", "erase 1 1 5 5", "wait 1"] {
            assert_eq!(shape(&line(text), picture), None, "{text}");
        }
    }

    #[test]
    fn a_shape_on_an_element_goes_around_it() {
        let area = Rect::new(400.0, 300.0, 80.0, 24.0);
        assert_eq!(on("box", area), Shape::Box(area.grown(4.0)));
        assert_eq!(on("ellipse", area), Shape::Oval(Rect::new(390.0, 292.0, 100.0, 40.0)));
        let Shape::Oval(circle) = on("circle", area) else {
            panic!()
        };
        assert!(circle.center() == area.center() && circle.w == circle.h && circle.w > 80.0);
        assert_eq!(
            on("step 2", area),
            Shape::Step(2, Point::new(396.0, 312.0)),
            "on its left edge"
        );
        assert_eq!(on("label", area), Shape::Label(Point::new(440.0, 330.0)));
        assert_eq!(on("card", area), Shape::Note(area));
        assert_eq!(on("answer", area), Shape::Answer(Some(area)));
    }

    #[test]
    fn an_arrow_to_an_element_comes_from_where_there_is_room() {
        let arrow = |area: Rect| {
            let Shape::Arrow { from, to, .. } = on("arrow", area) else {
                panic!()
            };
            assert!(MAIN.grown(-12.0).contains(from), "{from:?}");
            assert!(
                !area.contains(to) && area.grown(7.0).contains(to),
                "just short of it: {to:?}"
            );
            from
        };
        let middle = Rect::new(400.0, 300.0, 80.0, 24.0);
        assert_eq!(arrow(middle), Point::new(310.0, 246.0));
        for (corner, from) in [
            (Rect::new(10.0, 10.0, 40.0, 20.0), Point::new(140.0, 84.0)),
            (Rect::new(1450.0, 10.0, 40.0, 20.0), Point::new(1360.0, 84.0)),
            (Rect::new(10.0, 950.0, 40.0, 20.0), Point::new(140.0, 896.0)),
        ] {
            assert_eq!(arrow(corner), from, "{corner:?}");
        }
    }

    #[test]
    fn the_eraser_has_an_area() {
        let picture = Mapping {
            width: 100,
            height: 100,
            display: 1,
            area: Rect::new(0.0, 0.0, 200.0, 200.0),
        };
        assert_eq!(
            area(&line("erase 10 10 5 5"), picture),
            Some(Rect::new(20.0, 20.0, 10.0, 10.0))
        );
        assert_eq!(area(&line("erase @save"), picture), None);
    }
}
