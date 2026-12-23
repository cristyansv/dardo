//! One drawing of the agent.

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGPath;
use objc2_quartz_core::{CALayer, CAShapeLayer};

use super::beam::beam;
use super::canvas::Canvas;
use super::glass::Around;
use super::outline::{Outline, holds, turning_point};
use super::parts::{Part, badge, note, tag, tie};
use super::place::{grown, point, rect};
use crate::colour::Colour;
use crate::dart::head;
use crate::drawing::Drawing;
use crate::geometry::Size;
use crate::layout;
use crate::progress::Progress;
use crate::shape::{Shape, Tool};
use crate::taken::Taken;
use crate::theme::{BLACK, Glow, WHITE};

pub(crate) struct Drawn {
    pub layer: Retained<CALayer>,
    pub reach: Reach,
    lines: Vec<Retained<CAShapeLayer>>,
    /// How much of the way they go: an arrow's line ends inside of its head.
    way: f64,
    /// There once the line is whole.
    fill: Option<Retained<CAShapeLayer>>,
    heads: Vec<Retained<CAShapeLayer>>,
    words: Option<Retained<CALayer>>,
    /// Where those are, or the few of a card.
    pub said: Option<Rect>,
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
    /// `card`: where the answer is, which is a window of its own. `taken`: what
    /// its words leave free.
    pub fn new(canvas: Canvas, drawing: &Drawing, display: Rect, card: Option<Rect>, taken: &Taken) -> Drawn {
        let mut drawn = Drawn {
            layer: canvas.group(),
            reach: Reach::default(),
            lines: Vec::new(),
            way: 1.0,
            fill: None,
            heads: Vec::new(),
            words: None,
            said: None,
            body: None,
        };
        let (colour, icon) = (drawing.colour, drawing.icon.as_deref());
        match &drawing.shape {
            Shape::Note(about) => {
                let part = note(canvas, &drawing.words, icon, colour);
                let area = room(canvas, &drawing.shape, part.size, display, taken);
                drawn.link(canvas, area, *about, colour);
                drawn.reach.solid.push(area);
                drawn.add_body(part, area);
                drawn.said = Some(area);
                return drawn;
            }
            Shape::Answer(_) | Shape::Failure => {
                let Some(card) = card else { return drawn };
                let around = Around::new(canvas);
                around.fit(Size::new(card.w, card.h), layout::CARD * canvas.zoom());
                around.layer.setPosition(point(Point::new(card.x, card.y)));
                drawn.layer.addSublayer(&around.layer);
                if let Shape::Answer(Some(about)) = &drawing.shape {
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
                    let area = canvas.sharp(part.size.around(*at));
                    drawn.reach.solid.push(area);
                    drawn.add_body(part, area);
                }
                if !drawing.words.is_empty() {
                    let part = tag(canvas, &drawing.words, icon, colour);
                    let area = room(canvas, &drawing.shape, part.size, display, taken);
                    drawn.say(part, area);
                }
            }
        }
        drawn.reach.close = Some(layout::close(&drawing.shape));
        drawn
    }

    /// Whether others are now where its words are, and those would be better
    /// off elsewhere.
    pub fn gives_way(&self, canvas: Canvas, shape: &Shape, display: Rect, taken: &Taken) -> bool {
        self.said.is_some_and(|area| {
            let size = Size::new(area.w, area.h);
            taken.hidden_by(area) > 0.0 && room(canvas, shape, size, display, taken) != area
        })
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
        for layer in &self.heads {
            layer.setOpacity(head as f32);
        }
        if let Some(layer) = &self.words {
            layer.setOpacity(words as f32);
        }
        if let Some(body) = &self.body {
            body.setAffineTransform(grown(scale));
        }
    }

    fn trace(&mut self, canvas: Canvas, drawing: &Drawing, outline: &Outline, colour: Option<Colour>) {
        let width = drawing.width;
        let path = outline.path();
        let pen = canvas.look.pen(colour);
        let area = drawing.shape.bounds().unwrap_or_default();
        let mut ends = (Point::new(area.x, area.y), Point::new(area.right(), area.bottom()));
        if let Shape::Arrow { from, to, straight } = drawing.shape {
            ends = (to, from);
            let long = 12.0 + 1.8 * width;
            self.way = 1.0 - (0.6 * long / from.distance(to).max(1.0)).min(0.5);
            let from = if straight { from } else { turning_point(from, to) };
            self.heads = [BLACK, WHITE].map(|ink| canvas.fill(&head(from, to, long), ink)).into();
        }
        let is_marker = matches!(drawing.shape, Shape::Ink(Tool::Marker, _));
        let (light, edge) = if is_marker { (0.38, 0.0) } else { (1.0, 1.5) };
        self.lines = vec![
            canvas.stroke(path, BLACK, width + edge),
            canvas.stroke(path, WHITE.faded(light), width),
        ];
        // It bends and it is wide: more room than that it does not need.
        let room = area.grown(width + 90.0);
        let part = |n: usize| -> Vec<&CALayer> {
            let head = self.heads.get(n).map(|head| &***head as &CALayer);
            [&**self.lines[n] as &CALayer].into_iter().chain(head).collect()
        };
        if !is_marker {
            // A dark edge, for places as bright as the light.
            let under = canvas.group();
            under.setOpacity(0.16);
            for part in part(0) {
                under.addSublayer(part);
            }
            self.layer.addSublayer(&under);
        }
        let glow = Glow::new(pen[1].faded(0.75), 6.0, 0.0);
        let lit = beam(canvas, room, &part(1), &pen, ends, (!is_marker).then_some(glow));
        self.layer.addSublayer(&lit);
        if let Shape::Box(_) = drawing.shape {
            let fill = canvas.fill(path, pen[1].faded(0.06));
            self.layer.addSublayer(&fill);
            self.fill = Some(fill);
        }
        self.reach.band = outline.band((width + 8.0).max(12.0));
    }

    fn say(&mut self, part: Part, area: Rect) {
        part.layer.setFrame(rect(area));
        self.layer.addSublayer(&part.layer);
        self.words = Some(part.layer);
        self.said = Some(area);
        self.reach.solid.push(area);
    }

    fn add_body(&mut self, part: Part, area: Rect) {
        part.layer.setFrame(rect(area));
        self.layer.addSublayer(&part.layer);
        self.body = Some(part.layer);
    }

    fn link(&self, canvas: Canvas, card: Rect, about: Rect, colour: Option<Colour>) {
        if let Some(ends) = layout::link(card, about) {
            self.layer.addSublayer(&tie(canvas, ends, colour));
        }
    }
}

/// For the words of a drawing, where they hide the least.
fn room(canvas: Canvas, shape: &Shape, size: Size, display: Rect, taken: &Taken) -> Rect {
    let places = match shape {
        Shape::Note(about) => layout::note(size, *about, display.grown(-8.0), taken),
        shape => layout::label(shape, size, display, taken),
    };
    let best = taken.best(places.into_iter().map(|place| canvas.sharp(place)));
    best.expect("there is a place for everything")
}
