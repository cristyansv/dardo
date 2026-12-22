//! Whether a picture differs from the last one, cheaply: by how bright it is
//! at points spread evenly over it.

use crate::pixels::{Area, Painted};

/// Close enough together to notice a few typed letters.
const COLUMNS: usize = 256;
const ROWS: usize = 160;
/// Levels of light. What the screen itself wavers by is less.
const THRESHOLD: u8 = 6;

#[derive(Default)]
pub(crate) struct Gate {
    /// Of the last picture that differed, so that many small steps add up to
    /// a change.
    last: Option<Vec<u8>>,
}

impl Gate {
    /// Where it differs, in its own pixels; all of it when there was none
    /// before. `None`: nowhere.
    pub fn changed(&mut self, picture: &Painted) -> Option<Area> {
        let (width, height) = (picture.width(), picture.height());
        let points = sample(picture);
        let area = match &self.last {
            None => Area {
                x: 0,
                y: 0,
                w: width,
                h: height,
            },
            Some(last) => {
                let (columns, rows) = difference(last, &points)?;
                let pixel = |cell: usize, cells: usize, pixels: usize| cell * pixels / cells;
                let (x, y) = (pixel(columns.0, COLUMNS, width), pixel(rows.0, ROWS, height));
                Area {
                    x,
                    y,
                    w: pixel(columns.1, COLUMNS, width) - x,
                    h: pixel(rows.1, ROWS, height) - y,
                }
            }
        };
        self.last = Some(points);
        Some(area)
    }

    /// The next picture is of something else.
    pub fn forget(&mut self) {
        self.last = None;
    }
}

/// The points are in the middle of their cells.
fn sample(picture: &Painted) -> Vec<u8> {
    let middle = |cell: usize, cells: usize, pixels: usize| ((cell * pixels + pixels / 2) / cells).min(pixels - 1);
    let columns: Vec<_> = (0..COLUMNS).map(|x| middle(x, COLUMNS, picture.width())).collect();
    let mut points = Vec::with_capacity(COLUMNS * ROWS);
    let mut row = Vec::with_capacity(picture.width());
    for y in 0..ROWS {
        row.clear();
        picture.light(middle(y, ROWS, picture.height()), &mut row);
        points.extend(columns.iter().map(|x| row[*x]));
    }
    points
}

/// The columns and rows of cells, from the first to after the last, that hold
/// every point that changed.
fn difference(before: &[u8], now: &[u8]) -> Option<((usize, usize), (usize, usize))> {
    let mut changed: Option<((usize, usize), (usize, usize))> = None;
    for (y, (before, now)) in before.chunks(COLUMNS).zip(now.chunks(COLUMNS)).enumerate() {
        let differs = |x: &usize| before[*x].abs_diff(now[*x]) > THRESHOLD;
        let Some(first) = (0..COLUMNS).find(differs) else {
            continue;
        };
        let last = (first..COLUMNS).rfind(differs).unwrap_or(first) + 1;
        let (columns, rows) = changed.unwrap_or(((first, last), (y, y)));
        changed = Some(((columns.0.min(first), columns.1.max(last)), (rows.0, y + 1)));
    }
    changed
}

#[cfg(test)]
mod tests {
    use freefall_system::{Mapping, Rect};

    use super::*;
    use crate::pixels::Cover;
    use crate::pixels::testing::Drawing;

    fn picture(width: u32, height: u32) -> Mapping {
        Mapping {
            width,
            height,
            display: 1,
            area: Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
        }
    }

    fn see(gate: &mut Gate, drawing: &Drawing, secrets: &[Rect]) -> Option<[i64; 4]> {
        let size = picture(drawing.width as u32, drawing.height as u32);
        let cover = Cover::new(size, None, secrets);
        gate.changed(&Painted::new(drawing.planes(), &cover).unwrap())
            .map(Area::numbers)
    }

    fn area(x: usize, y: usize, w: usize, h: usize) -> Area {
        Area { x, y, w, h }
    }

    #[test]
    fn the_first_picture_is_all_new_and_the_same_one_is_not() {
        let mut gate = Gate::default();
        let mut drawing = Drawing::blank(1280, 800);
        assert_eq!(see(&mut gate, &drawing, &[]), Some([0, 0, 1280, 800]));
        assert_eq!(see(&mut gate, &drawing, &[]), None);
        drawing.fill(area(640, 400, 640, 400), 10);
        assert_eq!(see(&mut gate, &drawing, &[]), Some([640, 400, 640, 400]));
        assert_eq!(see(&mut gate, &drawing, &[]), None);
        gate.forget();
        assert_eq!(see(&mut gate, &drawing, &[]), Some([0, 0, 1280, 800]));
    }

    #[test]
    fn a_few_typed_letters_are_a_change_and_only_there() {
        let mut gate = Gate::default();
        let mut drawing = Drawing::blank(872, 576);
        see(&mut gate, &drawing, &[]);
        for stroke in 0..3 {
            drawing.fill(area(60 + stroke * 8, 130, 2, 20), 20);
        }
        let [x, y, w, h] = see(&mut gate, &drawing, &[]).unwrap();
        assert!(x <= 78 && x + w >= 60 && y <= 150 && y + h >= 130, "over the letters");
        assert!(w < 60 && h < 40, "and little more");
    }

    #[test]
    fn small_steps_add_up_to_a_change() {
        let mut gate = Gate::default();
        let mut drawing = Drawing::new(1280, 800, |_, _| 80);
        see(&mut gate, &drawing, &[]);
        let dot = area(45, 50, 5, 5);
        drawing.fill(dot, 84);
        assert_eq!(see(&mut gate, &drawing, &[]), None);
        drawing.fill(dot, 88);
        assert_eq!(see(&mut gate, &drawing, &[]), Some([45, 50, 5, 5]));
        assert_eq!(see(&mut gate, &drawing, &[]), None);
    }

    /// How often a picture changes would otherwise tell how much was typed.
    #[test]
    fn what_happens_in_a_password_field_is_no_change() {
        let mut gate = Gate::default();
        let mut drawing = Drawing::blank(1280, 800);
        let field = Rect::new(200.0, 200.0, 300.0, 30.0);
        see(&mut gate, &drawing, &[field]);
        drawing.fill(area(210, 205, 150, 20), 10);
        assert_eq!(see(&mut gate, &drawing, &[field]), None);
        assert!(see(&mut gate, &drawing, &[]).is_some());
    }

    #[test]
    fn a_picture_smaller_than_the_points_is_looked_at_too() {
        let mut gate = Gate::default();
        let mut drawing = Drawing::blank(40, 30);
        assert_eq!(see(&mut gate, &drawing, &[]), Some([0, 0, 40, 30]));
        drawing.fill(area(20, 15, 1, 1), 10);
        let [x, y, w, h] = see(&mut gate, &drawing, &[]).unwrap();
        assert!((19..=20).contains(&x) && (14..=15).contains(&y) && w <= 2 && h <= 2);
    }
}
