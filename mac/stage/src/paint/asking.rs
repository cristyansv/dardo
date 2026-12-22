//! A question with its two answers, and a light around them that runs out.

use std::time::Instant;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2_foundation::{NSNumber, NSString};
use objc2_quartz_core::{CABasicAnimation, CAGradientLayer, CALayer, CAMediaTiming, CAShapeLayer};

use super::canvas::{Canvas, cut, shade};
use super::lines::Lines;
use super::outline::Outline;
use super::place::rect;
use super::words::{Style, Words};
use crate::geometry::{Size, moved};
use crate::layout::{LINE, Row, SIDE};
use crate::mood::Mood;
use crate::question::Question;
use crate::signs::signs;
use crate::theme::{Glow, WHITE};

/// What the user can press by the companion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Button {
    Stop,
    Yes,
    No,
}

/// The answers take some of the room.
const WIDEST: f64 = 340.0;
/// Of a button, which is as far from the end of the glass as from its sides.
const HIGH: f64 = 30.0;
/// How wide the light is, and how far it lies inside of the edge.
const LIGHT: f64 = 1.75;
const INSET: f64 = 0.75;
/// More lines than that end in dots.
const MOST_LINES: usize = 3;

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
        let no = Words::new("No", Style::Strong, look.ink());
        let yes = Words::new("Yes", Style::Strong, look.surface());
        let about = asked(&question.about);
        let about = Lines::new(&about, Style::Large, look.ink(), WIDEST, MOST_LINES);
        let button = |words: &Words| Size::new((words.line(WIDEST).w + 30.0).max(52.0), HIGH);
        let mut row = Row::new(SIDE, about.size.h + LINE - about.pitch);
        let text = row.put(about.size);
        row.skip(SIDE);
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
        inside.addSublayer(&about.paint(canvas, text));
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
    let about = signs(about.trim_end_matches('.'));
    let asks = about.ends_with(['?', '!', '？', '！', '؟']);
    if asks { about } else { format!("{about}?") }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::theme::Look;

    #[test]
    fn it_ends_with_one_sign() {
        for (about, asks) in [
            ("Press Send", "Press Send?"),
            ("Press Send.", "Press Send?"),
            ("¿Lo envío?", "¿Lo envío?"),
            ("Say \"Go!\"", "Say “Go!”?"),
            ("送信しますか？", "送信しますか？"),
        ] {
            assert_eq!(asked(about), asks);
        }
    }

    #[test]
    fn nothing_on_it_is_cut_or_touches_the_next_thing() {
        let canvas = Canvas {
            look: Look::default(),
            scale: 1.0,
            still_at: None,
        };
        for about in ["Press Send", "Move 214 messages from last year to the bin", "Go"] {
            let question = Question::new(about, Duration::from_secs(5), Instant::now());
            let asking = Asking::new(canvas, &question, true);
            let [(_, no), (_, yes)] = asking.buttons;
            for (says, area) in [("No", no), ("Yes", yes)] {
                let wide = Words::new(says, Style::Strong, WHITE).line(WIDEST).w;
                assert!(area.w - wide >= 24.0, "{says} has room at its sides");
                assert_eq!(
                    [area.x, area.y, area.w, area.h].map(f64::fract),
                    [0.0; 4],
                    "{about}: it is sharp"
                );
            }
            assert!(
                no.right() + 6.0 == yes.x && yes.right() + 7.0 == asking.size.w,
                "{about}"
            );
            assert!(no.x >= SIDE + SIDE);
        }
    }
}
