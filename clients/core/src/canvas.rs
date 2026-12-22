//! A picture of the screen while it is put together: black, and on it what
//! was captured of the parts a plan lets the brain see. Nothing else gets in.

use freefall_picture::Picture;

use crate::backend::Frame;
use crate::plan::Mapping;
use crate::privacy::{CapturePlan, TargetBinding};

pub struct Canvas<'a> {
    plan: &'a CapturePlan,
    picture: Picture,
    mapping: Mapping,
    empty: bool,
}

impl<'a> Canvas<'a> {
    /// `scale`: how many pixels a point has, across and down.
    pub fn new(plan: &'a CapturePlan, scale: [f64; 2]) -> Canvas<'a> {
        let [_, _, w, h] = plan.region;
        let frame = [w * scale[0], h * scale[1]].map(|side| side.round().max(1.0) as u32);
        Canvas {
            plan,
            picture: Picture::black(frame[0] as usize, frame[1] as usize),
            mapping: Mapping {
                region: plan.region,
                frame,
            },
            empty: true,
        }
    }

    /// What was captured of an area: `[x, y, w, h]` in global points.
    pub fn show(&mut self, captured: &Picture, area: [f64; 4]) {
        let [x, y, ..] = self.mapping.to_picture(area);
        for part in self.plan.visible() {
            let pixels = self.picture.paste(captured, [x, y], self.mapping.to_picture(*part));
            self.empty &= pixels == 0;
        }
    }

    /// `None`: nothing of it was captured.
    pub fn frame(self, owner: Option<TargetBinding>) -> Option<Frame> {
        (!self.empty).then_some(Frame {
            picture: self.picture,
            owner,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 3] = [255, 0, 0];
    const BLUE: [u8; 3] = [0, 0, 255];
    const BLACK: [u8; 3] = [0; 3];

    fn of(width: usize, height: usize, color: [u8; 3]) -> Picture {
        Picture {
            width,
            height,
            rgb: color.repeat(width * height),
        }
    }

    fn plan(region: [f64; 4], keep: Option<Vec<[f64; 4]>>) -> CapturePlan {
        CapturePlan {
            region,
            windows: keep.as_ref().map(|keep| keep.len() as u32),
            keep,
        }
    }

    fn at(picture: &Picture, x: usize, y: usize) -> [u8; 3] {
        let start = (y * picture.width + x) * 3;
        [0, 1, 2].map(|color| picture.rgb[start + color])
    }

    #[test]
    fn of_an_app_only_its_windows_are_seen_and_the_upper_one_covers_the_lower() {
        let (lower, upper) = ([101.0, 101.0, 4.0, 4.0], [104.0, 102.0, 4.0, 4.0]);
        // Whatever the order of what may be seen.
        for keep in [vec![lower, upper], vec![upper, lower]] {
            let plan = plan([100.0, 100.0, 10.0, 6.0], Some(keep));
            let mut canvas = Canvas::new(&plan, [1.0; 2]);
            canvas.show(&of(4, 4, RED), lower);
            canvas.show(&of(4, 4, BLUE), upper);
            let picture = canvas.frame(None).unwrap().picture;
            assert_eq!((picture.width, picture.height), (10, 6));
            let colors = [(0, 0), (1, 1), (4, 2), (3, 4), (7, 5), (8, 1), (9, 5)].map(|(x, y)| at(&picture, x, y));
            assert_eq!(colors, [BLACK, RED, BLUE, RED, BLUE, BLACK, BLACK]);
        }
    }

    #[test]
    fn what_was_captured_beside_a_window_is_not_seen() {
        let plan = plan([0.0, 0.0, 5.0, 1.0], Some(vec![[1.0, 0.0, 2.0, 1.0]]));
        let mut canvas = Canvas::new(&plan, [1.0; 2]);
        canvas.show(&of(5, 1, RED), [0.0, 0.0, 5.0, 1.0]);
        let picture = canvas.frame(None).unwrap().picture;
        assert_eq!(
            [0, 1, 2, 3, 4].map(|x| at(&picture, x, 0)),
            [BLACK, RED, RED, BLACK, BLACK]
        );
    }

    #[test]
    fn of_a_screen_the_area_of_the_plan_is_cut_out() {
        // A display to the left of the first, at two pixels to a point.
        let mut screen = of(8, 4, RED);
        screen.paste(&of(2, 2, BLUE), [6, 2], [0, 0, 8, 4]);
        let plan = plan([-2.0, 0.0, 2.0, 2.0], None);
        let mut canvas = Canvas::new(&plan, [2.0; 2]);
        canvas.show(&screen, [-4.0, 0.0, 4.0, 2.0]);
        let picture = canvas.frame(None).unwrap().picture;
        assert_eq!((picture.width, picture.height), (4, 4));
        assert_eq!(
            [at(&picture, 1, 2), at(&picture, 2, 2), at(&picture, 3, 1)],
            [RED, BLUE, RED]
        );
    }

    #[test]
    fn a_picture_without_anything_on_it_is_none() {
        let plan = plan([0.0, 0.0, 5.0, 5.0], Some(vec![[1.0, 1.0, 2.0, 2.0]]));
        assert!(Canvas::new(&plan, [1.0; 2]).frame(None).is_none());
        let mut canvas = Canvas::new(&plan, [1.0; 2]);
        canvas.show(&of(1, 1, RED), [4.0, 4.0, 1.0, 1.0]);
        assert!(canvas.frame(None).is_none());
    }
}
