//! Words that come letter by letter, with a light on the newest of them.

use std::time::{Duration, Instant};

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_core_foundation::CGPoint;
use objc2_foundation::NSNumber;
use objc2_quartz_core::{CAGradientLayer, CALayer};

use super::canvas::{Canvas, cut, shade};
use super::looping::Loop;
use super::place::rect;
use super::words::{Style, Words};
use crate::bubble::{Bubble, Voice};
use crate::fitting::fitted;
use crate::flow::{Flow, reached};
use crate::geometry::Size;
use crate::layout::LINE;
use crate::theme::{Glow, WHITE};

/// No line is longer than that.
const WIDEST: f64 = 400.0;
/// Before a line and after it.
const SIDE: f64 = 18.0;
/// Of a long text only the last lines run by.
const RUN: usize = 12;
/// Letters come in over so much of a line behind the caret, and light is on so
/// much of it.
const SOFT: f64 = 20.0;
const LIT: f64 = 150.0;
const CARET: Size = Size::new(2.5, 19.0);
/// Under the newest letter.
const SHINE: Size = Size::new(150.0, 84.0);

/// How lines lie on the glass.
#[derive(Debug, Clone, Copy)]
struct Face {
    style: Style,
    /// From one line to the next.
    pitch: f64,
    /// More of them do not show at once.
    most: usize,
}

const LARGE: Face = Face {
    style: Style::Large,
    pitch: 22.0,
    most: 3,
};
/// For what is said at length.
const SMALL: Face = Face {
    style: Style::Body,
    pitch: 17.0,
    most: 8,
};

pub(crate) struct Speech {
    /// It ends where the glass does.
    pub layer: Retained<CALayer>,
    face: Face,
    /// Holds the lines, and goes up when there are more than show.
    page: Retained<CALayer>,
    /// The ones that go fade at the top.
    fading: Option<Retained<CAGradientLayer>>,
    lines: Vec<Line>,
    flow: Flow,
    caret: Retained<CALayer>,
    shine: Retained<CAGradientLayer>,
    /// More can come after the last letter.
    is_open: bool,
}

struct Line {
    layer: Retained<CALayer>,
    width: f64,
    /// Its letters come in where this ends.
    wipe: Retained<CAGradientLayer>,
    /// The same letters, lit.
    lit: Retained<CALayer>,
    light: Retained<CAGradientLayer>,
}

impl Speech {
    pub fn new(canvas: Canvas, bubble: &Bubble) -> Speech {
        let (face, text) = set(bubble);
        let ink = canvas.look.ink();
        let words = |text: &str| Words::new(text, face.style, ink);
        let all = words(&text).lines(WIDEST);
        // What is heard or written flows: its last lines are the news.
        let first = all.len().saturating_sub(RUN);
        let (gone, all) = all.split_at(first);
        let known = bubble
            .known
            .saturating_sub(gone.iter().map(|line| line.chars().count()).sum());
        let (on, letters) = reached(all.iter().map(String::as_str), known);
        let widths: Vec<f64> = all.iter().map(|line| words(line.trim_end()).line(WIDEST).w).collect();
        let before: String = all.get(on).map_or("", String::as_str).chars().take(letters).collect();
        let from =
            widths[..on].iter().sum::<f64>() + words(&before).line(WIDEST).w.min(*widths.get(on).unwrap_or(&0.0));

        let layer = canvas.group();
        let page = canvas.group();
        let shine = shine(canvas);
        page.addSublayer(&shine);
        let mut lines = Vec::new();
        for (n, (text, width)) in all.iter().zip(&widths).enumerate() {
            let line = Line::new(canvas, text.trim_end(), face, *width);
            line.layer.setFrame(rect(Rect::new(
                SIDE,
                face.top() + n as f64 * face.pitch,
                width + SOFT,
                face.pitch,
            )));
            page.addSublayer(&line.layer);
            lines.push(line);
        }
        let caret = caret(canvas);
        page.addSublayer(&caret);
        let is_open = bubble.voice != Voice::Said;
        if is_open {
            let waits = Loop {
                waits: Duration::from_millis(500),
                ..Loop::returning("opacity", 1.0, 0.2, Duration::from_millis(520))
            };
            waits.run(&caret, canvas);
        }
        let shows = Size::new(WIDEST + 2.0 * SIDE, face.height(face.most as f64)).at(0.0, 0.0);
        let window = canvas.group();
        window.setFrame(rect(shows));
        window.addSublayer(&page);
        let fading = (lines.len() > face.most).then(|| fading(canvas, shows));
        if let Some(fading) = &fading {
            cut(&window, fading);
        }
        layer.setMasksToBounds(true);
        layer.addSublayer(&window);
        Speech {
            layer,
            face,
            page,
            fading,
            lines,
            flow: Flow::new(widths, from),
            caret,
            shine,
            is_open,
        }
    }

    pub fn fit(&self, size: Size, round: f64) {
        self.layer.setFrame(rect(size.at(0.0, 0.0)));
        self.layer.setCornerRadius(round);
    }

    /// How much room it takes when so much of what is new has come.
    pub fn size(&self, come: f64) -> Size {
        let along = self.flow.along(come);
        let rows = self.flow.rows(along).min(self.face.most as f64);
        Size::new((self.flow.width(along) + 2.0 * SIDE).max(LINE), self.face.height(rows))
    }

    pub fn show(&self, bubble: &Bubble, come: f64, now: Instant) {
        let light = bubble.light(now);
        let along = self.flow.along(come);
        for (line, x) in self.lines.iter().zip(self.flow.on_lines(along)) {
            line.show(x, light);
        }
        let (row, x) = self.flow.caret(along);
        let middle = Point::new(SIDE + x + 2.0, self.face.top() + (row as f64 + 0.5) * self.face.pitch);
        self.caret.setFrame(rect(CARET.around(middle)));
        self.caret.setHidden(!self.is_open && light == 0.0);
        self.shine.setFrame(rect(SHINE.around(middle)));
        self.shine.setOpacity(light as f32);
        let up = (self.flow.rows(along) - self.face.most as f64).max(0.0);
        self.page.setPosition(CGPoint::new(0.0, -up * self.face.pitch));
        if let Some(fading) = &self.fading {
            fade_at_top(fading, up.min(1.0));
        }
    }
}

impl Face {
    /// With so many lines.
    fn height(self, rows: f64) -> f64 {
        2.0 * self.top() + rows * self.pitch
    }

    /// Over the first line. A single one is as high in every face.
    fn top(self) -> f64 {
        (LINE - self.pitch) / 2.0
    }
}

impl Line {
    fn new(canvas: Canvas, text: &str, face: Face, width: f64) -> Line {
        let words = |ink| Words::new(text, face.style, ink);
        let high = words(WHITE).line(WIDEST).h;
        let place = Rect::new(0.0, (face.pitch - high) / 2.0, width + 1.0, high);
        let layer = canvas.group();
        layer.addSublayer(&canvas.line(&words(canvas.look.ink()), place));
        let lit = canvas.group();
        lit.setFrame(rect(Rect::new(0.0, 0.0, width + 1.0, face.pitch)));
        let fresh = canvas.look.fresh();
        let colours = [fresh[0].faded(0.0), fresh[0], fresh[1], fresh[2], fresh[3]];
        let light = canvas.gradient(Rect::new(0.0, 0.0, LIT, face.pitch), &colours, (0.0, 0.5), (1.0, 0.5));
        lit.addSublayer(&light);
        cut(&lit, &canvas.line(&words(WHITE), place));
        layer.addSublayer(&lit);
        let long = width + SOFT;
        let wipe = canvas.gradient(
            Rect::new(0.0, 0.0, long, face.pitch),
            &[WHITE, WHITE, WHITE.faded(0.0)],
            (0.0, 0.5),
            (1.0, 0.5),
        );
        locate(&wipe, &[0.0, 1.0 - SOFT / long, 1.0]);
        Line {
            layer,
            width,
            wipe,
            lit,
            light,
        }
    }

    /// `x`: where the caret is, from its start.
    fn show(&self, x: f64, light: f64) {
        self.layer.setHidden(x <= 0.0);
        // When the caret has come to the end, the last letters still do.
        let end = x + SOFT * (4.0 * (1.0 - light)).min(1.0);
        let long = self.width + SOFT;
        if end >= long {
            // SAFETY: a layer needs no mask.
            unsafe { self.layer.setMask(None) };
        } else {
            self.wipe
                .setPosition(CGPoint::new(end - long / 2.0, self.wipe.position().y));
            cut(&self.layer, &self.wipe);
        }
        let is_lit = light > 0.0 && x - LIT < self.width;
        self.lit.setHidden(!is_lit);
        self.lit.setOpacity(light as f32);
        self.light
            .setPosition(CGPoint::new(x + 6.0 - LIT / 2.0, self.light.position().y));
    }
}

/// In which face, and as much of it as there is room for.
fn set(bubble: &Bubble) -> (Face, String) {
    let lines = |text: &str, face: Face| Words::new(text, face.style, WHITE).lines(WIDEST).len();
    if bubble.voice != Voice::Said || lines(&bubble.text, LARGE) < LARGE.most {
        return (LARGE, bubble.text.clone());
    }
    let text = fitted(&bubble.text, |text| lines(text, SMALL) <= SMALL.most);
    (SMALL, text)
}

fn caret(canvas: Canvas) -> Retained<CALayer> {
    let [_, _, near, new] = canvas.look.fresh();
    let caret = canvas.gradient(CARET.at(0.0, 0.0), &[new, near], (0.5, 0.0), (0.5, 1.0));
    caret.setCornerRadius(CARET.w / 2.0);
    shade(&caret, Glow::new(near, 5.0, 0.0));
    caret.into_super()
}

/// The light of the newest letter on the glass.
fn shine(canvas: Canvas) -> Retained<CAGradientLayer> {
    let [_, far, near, _] = canvas.look.fresh();
    canvas.radial(
        SHINE.at(0.0, 0.0),
        &[near.faded(0.34), near.faded(0.17), far.faded(0.05), far.faded(0.0)],
    )
}

fn fading(canvas: Canvas, area: Rect) -> Retained<CAGradientLayer> {
    let clear = WHITE.faded(0.0);
    canvas.gradient(area, &[clear, clear, WHITE, WHITE], (0.5, 0.0), (0.5, 1.0))
}

/// Nothing shows over the first of the lines that stay. `up`: how far the one
/// before has gone, from 0 to 1.
fn fade_at_top(fading: &CAGradientLayer, up: f64) {
    let high = fading.bounds().size.height;
    locate(fading, &[0.0, up * 9.0 / high, (up * 16.0 / high).max(0.001), 1.0]);
}

/// Where along a gradient each of its colours is.
fn locate(gradient: &CAGradientLayer, places: &[f64]) {
    let places: Vec<_> = places.iter().map(|place| NSNumber::new_f64(*place)).collect();
    gradient.setLocations(Some(&objc2_foundation::NSArray::from_retained_slice(&places)));
}
