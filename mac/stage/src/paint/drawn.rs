//! One drawing of the agent.

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGPath;
use objc2_quartz_core::{CALayer, CAShapeLayer};

use super::canvas::{Canvas, shade};
use super::outline::{Outline, holds, turning_point};
use super::parts::{Part, badge, note, tag, text, tie};
use super::place::{grown, rect};
use crate::colour::Colour;
use crate::curve::head;
use crate::drawing::Drawing;
use crate::layout;
use crate::progress::Progress;
use crate::shape::{Shape, Tool};
use crate::theme::{BLACK, Glow};

pub(crate) struct Drawn {
    pub layer: Retained<CALayer>,
    pub reach: Reach,
    lines: Vec<Retained<CAShapeLayer>>,
    /// How much of the way they go: an arrow's line ends inside of its head.
    way: f64,
    /// There once the line is whole.
    fill: Option<Retained<CAShapeLayer>>,
    head: Option<Retained<CALayer>>,
    words: Option<Retained<CALayer>>,
    /// What grows while it comes.
    body: Option<Retained<CALayer>>,
}

/// Where the pointer is on a drawing. The inside of a box is not: it belongs
/// to the app under it.
#[derive(Default)]
pub(crate) struct Reach {
    solid: Vec<Rect>,
    band: Option<CFRetained<CGPath>>,
    pub close: Option<Rect>,
}

impl Reach {
    pub fn solids(&self) -> impl Iterator<Item = Rect> + Clone {
        self.solid.iter().copied()
    }

    /// The solid part of it that a place is on.
    pub fn solid_at(&self, place: Point) -> Option<Rect> {
        self.solids().find(|area| area.contains(place))
    }

    pub fn is_on_line(&self, place: Point) -> bool {
        self.band.as_ref().is_some_and(|band| holds(band, place))
    }
}

impl Drawn {
    /// `card`: where the answer is, which is a window of its own.
    pub fn new(canvas: Canvas, drawing: &Drawing, display: Rect, card: Option<Rect>) -> Drawn {
        let mut drawn = Drawn {
            layer: canvas.group(),
            reach: Reach::default(),
            lines: Vec::new(),
            way: 1.0,
            fill: None,
            head: None,
            words: None,
            body: None,
        };
        let colour = drawing.colour.unwrap_or(canvas.look.orange());
        let icon = drawing.icon.as_deref();
        match &drawing.shape {
            Shape::Text(_) => drawn.say(text(canvas, &drawing.words, colour), drawing, display),
            Shape::Note(about) => {
                let part = note(canvas, &drawing.words, icon, colour);
                let area = layout::card(part.size, Some(about.grown(1.0)), display.grown(-8.0));
                drawn.link(canvas, area, *about, colour);
                drawn.reach.solid.push(area);
                drawn.add_body(part, area);
                return drawn;
            }
            Shape::Answer(about) => {
                if let (Some(about), Some(card)) = (about, card) {
                    drawn.link(canvas, card, *about, colour);
                }
                return drawn;
            }
            shape => {
                if let Some(outline) = Outline::of(shape) {
                    drawn.trace(canvas, drawing, &outline, colour);
                }
                if let Shape::Step(number, at) = shape {
                    let part = badge(canvas, *number, colour);
                    let area = part.size.around(*at);
                    drawn.reach.solid.push(area);
                    drawn.add_body(part, area);
                }
                if !drawing.words.is_empty() {
                    drawn.say(tag(canvas, &drawing.words, icon, colour), drawing, display);
                }
            }
        }
        drawn.reach.close = Some(layout::close(&drawing.shape));
        drawn
    }

    /// So far drawn, and as visible as it is then.
    pub fn show(&self, shape: &Shape, drawn: f64, opacity: f64) {
        let Progress {
            line,
            head,
            words,
            scale,
        } = Progress::of(shape, drawn);
        self.layer.setOpacity(opacity as f32);
        for layer in &self.lines {
            layer.setStrokeEnd(line * self.way);
            // The round end of a line without a length is a dot.
            layer.setHidden(line == 0.0);
        }
        if let Some(fill) = &self.fill {
            fill.setHidden(line < 1.0);
        }
        if let Some(layer) = &self.head {
            layer.setOpacity(head as f32);
        }
        if let Some(layer) = &self.words {
            layer.setOpacity(words as f32);
        }
        if let Some(body) = &self.body {
            body.setAffineTransform(grown(scale));
        }
    }

    fn trace(&mut self, canvas: Canvas, drawing: &Drawing, outline: &Outline, colour: Colour) {
        let width = drawing.width;
        let path = outline.path();
        let mut into = self.layer.clone();
        if matches!(drawing.shape, Shape::Ink(Tool::Marker, _)) {
            self.lines.push(canvas.stroke(path, colour.faded(0.38), width));
        } else {
            // Light around it for dark places, and a dark edge for bright ones.
            let lit = canvas.group();
            shade(&lit, Glow::new(colour, 5.0, 0.0));
            self.layer.addSublayer(&lit);
            let edge = canvas.stroke(path, BLACK.faded(0.28), width + 2.5);
            self.lines = vec![edge, canvas.stroke(path, colour, width)];
            into = lit;
        }
        for line in &self.lines {
            into.addSublayer(line);
        }
        if let Shape::Box(_) = drawing.shape {
            let fill = canvas.fill(path, colour.faded(0.08));
            self.layer.addSublayer(&fill);
            self.fill = Some(fill);
        }
        if let Shape::Arrow { from, to, straight } = drawing.shape {
            let size = 11.0 + 1.6 * width;
            self.way = 1.0 - (0.6 * size / from.distance(to).max(1.0)).min(0.5);
            let from = if straight { from } else { turning_point(from, to) };
            let head = arrow_head(canvas, head(from, to, size), to, colour);
            into.addSublayer(&head);
            self.head = Some(head);
        }
        self.reach.band = outline.band((width + 8.0).max(12.0));
    }

    fn say(&mut self, part: Part, drawing: &Drawing, display: Rect) {
        let area = layout::label(&drawing.shape, part.size, display);
        part.layer.setFrame(rect(area));
        self.layer.addSublayer(&part.layer);
        self.words = Some(part.layer);
        self.reach.solid.push(area);
    }

    fn add_body(&mut self, part: Part, area: Rect) {
        part.layer.setFrame(rect(area));
        self.layer.addSublayer(&part.layer);
        self.body = Some(part.layer);
    }

    fn link(&self, canvas: Canvas, card: Rect, about: Rect, colour: Colour) {
        if let Some(ends) = layout::link(card, about) {
            self.layer.addSublayer(&tie(canvas, ends, colour));
        }
    }
}

fn arrow_head(canvas: Canvas, [left, right]: [Point; 2], tip: Point, colour: Colour) -> Retained<CALayer> {
    let outline = Outline::new().start(tip).line(left).line(right).close();
    let edge = canvas.stroke(outline.path(), BLACK.faded(0.28), 2.5);
    edge.addSublayer(&canvas.fill(outline.path(), colour));
    edge.into_super()
}
