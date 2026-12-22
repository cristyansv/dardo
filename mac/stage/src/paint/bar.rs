//! The line of light under what an answer is about.

use objc2::rc::Retained;
use objc2_core_foundation::CGPoint;
use objc2_quartz_core::CAGradientLayer;

use super::canvas::Canvas;
use super::place::rect;
use crate::underline::Underline;

pub(crate) struct Bar {
    pub layer: Retained<CAGradientLayer>,
    line: Underline,
}

impl Bar {
    pub fn new(canvas: Canvas, mut line: Underline) -> Bar {
        // Its edges are sharp.
        line.area.y = canvas.pixel(line.area.y);
        line.area.h = canvas.pixel(line.area.h);
        let layer = canvas.gradient(line.area, &canvas.look.underline(), (0.0, 0.5), (1.0, 0.5));
        layer.setCornerRadius(line.area.h / 2.0);
        Bar { layer, line }
    }

    /// So much of it. Its light stays where it is.
    pub fn show(&self, share: f64) {
        let seen = self.line.grown(share);
        self.layer.setHidden(seen.w <= 0.0);
        if seen.w > 0.0 {
            let place = |x: f64| CGPoint::new((x - seen.x) / seen.w, 0.5);
            let (left, right) = (place(self.line.area.x), place(self.line.area.right()));
            let (first, last) = if self.line.is_from_right {
                (right, left)
            } else {
                (left, right)
            };
            self.layer.setFrame(rect(seen));
            self.layer.setStartPoint(first);
            self.layer.setEndPoint(last);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Look;

    #[test]
    fn its_light_stays_where_it_is_while_it_grows() {
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: None,
        };
        for is_from_right in [false, true] {
            let line = Underline::new(20.0..60.0, 10.1, 10.0, is_from_right);
            let bar = Bar::new(canvas, line);
            // Where its first colour is, and its last one.
            let light = |share: f64| {
                bar.show(share);
                let area = bar.layer.frame();
                [bar.layer.startPoint(), bar.layer.endPoint()].map(|at| area.origin.x + at.x * area.size.width)
            };
            let all = if is_from_right { [60.0, 20.0] } else { [20.0, 60.0] };
            for share in [0.1, 0.5, 1.0] {
                let light = light(share);
                assert!(
                    light.iter().zip(all).all(|(is, was)| (is - was).abs() < 1e-9),
                    "{light:?}"
                );
                assert!((bar.layer.frame().size.width - 40.0 * share).abs() < 1e-9);
            }
            assert_eq!((bar.layer.frame().origin.y, bar.layer.cornerRadius()), (13.0, 1.0));
            assert!(!bar.layer.isHidden());
            bar.show(0.0);
            assert!(bar.layer.isHidden());
        }
    }
}
