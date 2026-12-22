//! A sheet of glass for words to lie on: its tint, the light on its edge and
//! the shadow under it. Layers cannot blur the screen behind it: the overlay
//! lays a view of AppKit under it that does.

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2_quartz_core::{CAGradientLayer, CALayer, CAShapeLayer, kCAFillRuleEvenOdd};

use super::canvas::{Canvas, colour, cut, shade};
use super::outline::Outline;
use super::place::rect;
use crate::colour::Colour;
use crate::geometry::Size;
use crate::theme::{SHADOWS, WHITE};

/// Where the screen is to be blurred.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pane {
    pub area: Rect,
    pub round: f64,
    pub opacity: f64,
}

/// Its places are from its own top left corner.
pub(crate) struct Glass {
    pub layer: Retained<CALayer>,
    casts: [Retained<CALayer>; SHADOWS.len()],
    /// All but the sheet: one would see its shadow through it.
    around: Retained<CAShapeLayer>,
    tint: Retained<CAGradientLayer>,
    rim: Retained<CAGradientLayer>,
    rim_line: Retained<CALayer>,
    edge: Retained<CALayer>,
    edge_width: f64,
}

impl Glass {
    /// `tint`: from its top to its bottom.
    pub fn new(canvas: Canvas, tint: [Colour; 2]) -> Glass {
        let look = canvas.look;
        let layer = canvas.group();
        let shadow = canvas.group();
        let casts = SHADOWS.map(|glow| {
            let cast = canvas.group();
            shade(&cast, glow);
            shadow.addSublayer(&cast);
            cast
        });
        let around = canvas.fill(Outline::new().path(), WHITE);
        // SAFETY: a constant of Core Animation.
        around.setFillRule(unsafe { kCAFillRuleEvenOdd });
        cut(&shadow, &around);

        let tint = canvas.gradient(Rect::default(), &tint, (0.5, 0.0), (0.5, 1.0));
        let rim = canvas.gradient(Rect::default(), &look.rim(), (0.5, 0.0), (0.5, 1.0));
        rim.setHidden(!look.is_glass());
        let rim_line = canvas.group();
        rim_line.setBorderColor(Some(&colour(WHITE)));
        rim_line.setBorderWidth(1.0);
        cut(&rim, &rim_line);
        let (ink, edge_width) = look.edge();
        let edge = canvas.group();
        edge.setBorderColor(Some(&colour(ink)));
        edge.setBorderWidth(edge_width);
        for part in [&shadow, &tint, &rim, &edge] as [&CALayer; 4] {
            layer.addSublayer(part);
        }
        Glass {
            layer,
            casts,
            around,
            tint,
            rim,
            rim_line,
            edge,
            edge_width,
        }
    }

    pub fn fit(&self, size: Size, round: f64) {
        let area = size.at(0.0, 0.0);
        self.layer.setFrame(rect(area));
        let outline = Outline::new().rounded(area, round);
        for cast in &self.casts {
            cast.setShadowPath(Some(outline.path()));
        }
        let all = Outline::new().rounded(area.grown(80.0), 0.0).rounded(area, round);
        self.around.setPath(Some(all.path()));
        for layer in [&self.tint, &self.rim, &self.rim_line] as [&CALayer; 3] {
            layer.setFrame(rect(area));
            layer.setCornerRadius(round);
        }
        self.edge.setFrame(rect(area.grown(self.edge_width)));
        self.edge.setCornerRadius(round + self.edge_width);
    }
}
