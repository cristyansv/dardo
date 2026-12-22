//! A question with its two answers, and a light around them that runs out.

use std::time::Instant;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2_foundation::{NSNumber, NSString};
use objc2_quartz_core::{CABasicAnimation, CAGradientLayer, CALayer, CAMediaTiming, CAShapeLayer};

use super::canvas::{Canvas, cut, shade};
use super::outline::Outline;
use super::place::rect;
use super::words::{Style, Words};
use crate::geometry::{Size, moved};
use crate::layout::{LINE, Row};
use crate::mood::Mood;
use crate::question::Question;
use crate::theme::{Glow, WHITE};

/// What the user can press by the companion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Button {
    Stop,
    Yes,
    No,
}

const WIDEST: f64 = 340.0;
/// Of a button, which is as far from the end of the glass as from its sides.
const HIGH: f64 = 31.0;
/// How wide the light is, and how far it lies inside of the edge.
const LIGHT: f64 = 1.75;
const INSET: f64 = 0.75;
/// More lines than that end in dots.
const MOST_LINES: usize = 3;
/// From one line to the next.
const PITCH: f64 = 22.0;

/// Its places are from its own top left corner.
pub(crate) struct Asking {
    pub layer: Retained<CALayer>,
    /// The words and the answers, which end where the glass does.
    inside: Retained<CALayer>,
    pub size: Size,
    pub buttons: [(Button, Rect); 2],
    canvas: Canvas,
    ring: Retained<CAGradientLayer>,
    /// The part of it that is lit.
    lit: Retained<CAShapeLayer>,
    /// The companion is at its left, and there the light ends.
    is_right: bool,
    /// Whether its time stood still when it was last lit.
    is_held: Option<bool>,
}

impl Asking {
    pub fn new(canvas: Canvas, question: &Question, is_right: bool) -> Asking {
        let look = canvas.look;
        let words = |text: &str| Words::new(text, Style::Large, look.ink());
        let label = |text: &str, ink| Words::new(text, Style::Label, ink);
        let (no, yes) = (label("No", look.ink()), label("Yes", look.surface()));
        let mut lines = words(&asked(&question.about)).lines(WIDEST);
        // The last one has the rest, and shows as much of it as it can.
        let rest = lines.split_off(lines.len().min(MOST_LINES) - 1).concat();
        lines.push(rest);
        let lines: Vec<Words> = lines.iter().map(|line| words(line.trim_end())).collect();
        let wide = lines.iter().map(|line| line.line(WIDEST).w).fold(0.0, f64::max);
        let text = Size::new(wide, lines.len() as f64 * PITCH);
        let button = |words: &Words| Size::new((words.line(WIDEST).w + 30.0).max(52.0), HIGH);
        let mut row = Row::new(18.0, text.h + LINE - PITCH);
        let text = row.put(text);
        row.skip(18.0);
        let on_no = row.put(button(&no));
        row.skip(6.0);
        let on_yes = row.put(button(&yes));
        row.skip((LINE - HIGH) / 2.0);

        let size = row.size();
        let inside = canvas.group();
        inside.setMasksToBounds(true);
        let colours = look.light(Mood::Asking);
        let ring = canvas.gradient(size.at(0.0, 0.0), &colours[1..], (0.0, 0.5), (1.0, 0.5));
        let lit = canvas.stroke(Outline::new().path(), WHITE, LIGHT);
        cut(&ring, &lit);
        let shines = canvas.group();
        shade(&shines, Glow::new(colours[2], 6.0, 0.0));
        shines.addSublayer(&ring);
        for (n, line) in lines.iter().enumerate() {
            let size = line.line(WIDEST);
            let y = text.y + n as f64 * PITCH + (PITCH - size.h) / 2.0;
            inside.addSublayer(&canvas.line(line, size.at(text.x, y)));
        }
        let face = |area: Rect| Outline::new().rounded(area, HIGH / 2.0);
        inside.addSublayer(&canvas.fill(face(on_no).path(), look.ink().faded(0.12)));
        inside.addSublayer(&canvas.fill(face(on_yes).path(), look.ink()));
        for (words, area) in [(no, on_no), (yes, on_yes)] {
            inside.addSublayer(&canvas.line(&words, words.line(WIDEST).around(area.center())));
        }
        let layer = canvas.group();
        layer.addSublayer(&inside);
        layer.addSublayer(&shines);
        Asking {
            layer,
            inside,
            size,
            buttons: [(Button::No, on_no), (Button::Yes, on_yes)],
            canvas,
            ring,
            lit,
            is_right,
            is_held: None,
        }
    }

    /// The light goes along the edge of the glass, and shines beyond it.
    pub fn fit(&self, size: Size, round: f64) {
        let area = size.at(0.0, 0.0);
        self.inside.setFrame(rect(area));
        self.inside.setCornerRadius(round);
        self.ring.setFrame(rect(area.grown(LIGHT)));
        let way = moved(area.grown(-INSET), LIGHT, LIGHT);
        let way = Outline::new().around(way, round - INSET, self.is_right);
        self.lit.setPath(Some(way.path()));
    }

    /// It runs out by itself, back to the companion, and stands still while
    /// the user is about to answer.
    pub fn show(&mut self, question: &Question, now: Instant) {
        if self.is_held == Some(question.is_held()) {
            return;
        }
        self.is_held = Some(question.is_held());
        let left = question.left(now).as_secs_f64();
        let gone = 0.5 * (1.0 - left / question.lasts.as_secs_f64());
        self.lit.removeAllAnimations();
        self.lit.setStrokeStart(gone);
        self.lit.setStrokeEnd(1.0 - gone);
        if question.is_held() || self.canvas.still_at.is_some() {
            return;
        }
        for (what, from) in [("strokeStart", gone), ("strokeEnd", 1.0 - gone)] {
            let runs = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(what)));
            // SAFETY: both ends of a stroke are numbers.
            unsafe {
                runs.setFromValue(Some(&NSNumber::new_f64(from)));
                runs.setToValue(Some(&NSNumber::new_f64(0.5)));
            }
            runs.setDuration(left);
            self.lit.addAnimation_forKey(&runs, None);
        }
    }
}

/// "Press Send" is what it would do.
fn asked(about: &str) -> String {
    let about = about.trim_end_matches(['.', '?']);
    format!("{about}?")
}
