//! A sheet of glass for words to lie on: its tint and the light on its edge,
//! and what is around it. Layers cannot blur the screen behind it: the overlay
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
    around: Option<Around>,
    tint: Retained<CAGradientLayer>,
    rim: Retained<CAGradientLayer>,
    rim_line: Retained<CALayer>,
}

/// The shadow of a sheet, and a fine line against what is as light or as dark
/// as it. Its places are from the top left corner of the sheet.
pub(crate) struct Around {
    pub layer: Retained<CALayer>,
    casts: [Retained<CALayer>; SHADOWS.len()],
    /// All but the sheet: one would see its shadow through it.
    beyond: Retained<CAShapeLayer>,
    edge: Retained<CALayer>,
    edge_width: f64,
}

impl Glass {
    /// `tint`: from its top to its bottom.
    pub fn new(canvas: Canvas, tint: [Colour; 2]) -> Glass {
        let mut glass = Glass::alone(canvas, tint);
        let around = Around::new(canvas);
        glass.layer.insertSublayer_atIndex(&around.layer, 0);
        glass.around = Some(around);
        glass
    }

    /// Without what is around it.
    pub fn alone(canvas: Canvas, tint: [Colour; 2]) -> Glass {
        let look = canvas.look;
        let layer = canvas.group();
        let tint = canvas.gradient(Rect::default(), &tint, (0.5, 0.0), (0.5, 1.0));
        let rim = canvas.gradient(Rect::default(), &look.rim(), (0.5, 0.0), (0.5, 1.0));
        rim.setHidden(!look.is_glass());
        let rim_line = canvas.group();
        rim_line.setBorderColor(Some(&colour(WHITE)));
        rim_line.setBorderWidth(1.0);
        cut(&rim, &rim_line);
        layer.addSublayer(&tint);
        layer.addSublayer(&rim);
        Glass {
            layer,
            around: None,
            tint,
            rim,
            rim_line,
        }
    }

    pub fn fit(&self, size: Size, round: f64) {
        let area = size.at(0.0, 0.0);
        self.layer.setFrame(rect(area));
        for layer in [&self.tint, &self.rim, &self.rim_line] as [&CALayer; 3] {
            layer.setFrame(rect(area));
            layer.setCornerRadius(round);
        }
        if let Some(around) = &self.around {
            around.fit(size, round);
        }
    }
}

impl Around {
    pub fn new(canvas: Canvas) -> Around {
        let layer = canvas.group();
        let shadow = canvas.group();
        let casts = SHADOWS.map(|glow| {
            let cast = canvas.group();
            shade(&cast, glow);
            shadow.addSublayer(&cast);
            cast
        });
        let beyond = canvas.fill(Outline::new().path(), WHITE);
        // SAFETY: a constant of Core Animation.
        beyond.setFillRule(unsafe { kCAFillRuleEvenOdd });
        cut(&shadow, &beyond);
        let (ink, edge_width) = canvas.look.edge();
        let edge = canvas.group();
        edge.setBorderColor(Some(&colour(ink)));
        edge.setBorderWidth(edge_width);
        layer.addSublayer(&shadow);
        layer.addSublayer(&edge);
        Around {
            layer,
            casts,
            beyond,
            edge,
            edge_width,
        }
    }

    pub fn fit(&self, size: Size, round: f64) {
        let area = size.at(0.0, 0.0);
        let outline = Outline::new().rounded(area, round);
        for cast in &self.casts {
            cast.setShadowPath(Some(outline.path()));
        }
        let all = Outline::new().rounded(area.grown(80.0), 0.0).rounded(area, round);
        self.beyond.setPath(Some(all.path()));
        self.edge.setFrame(rect(area.grown(self.edge_width)));
        self.edge.setCornerRadius(round + self.edge_width);
    }
}
