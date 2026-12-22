//! What the agent does in a moment, and under it how to stop that.

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::canvas::Canvas;
use super::lines::Lines;
use super::place::rect;
use super::words::Style;
use crate::geometry::Size;
use crate::layout::{LINE, SIDE, WIDEST};
use crate::notice::Notice;
use crate::signs::signs;

/// More lines than that end in dots. How to stop it has its own.
const MOST_LINES: usize = 3;
/// Between the two: they are two sentences.
const APART: f64 = 4.0;

pub(crate) struct Telling {
    /// It ends where the glass does.
    pub layer: Retained<CALayer>,
    pub size: Size,
}

impl Telling {
    pub fn new(canvas: Canvas, notice: &Notice) -> Telling {
        let texts = [notice.about.trim_end_matches('.'), &notice.stops];
        let ink = canvas.look.ink();
        let texts = texts.map(|text| Lines::new(&signs(text), Style::Large, ink, WIDEST, MOST_LINES));
        let wide = texts.iter().map(|text| text.size.w).fold(0.0, f64::max);
        let layer = canvas.group();
        layer.setMasksToBounds(true);
        let above = (LINE - texts[0].pitch) / 2.0;
        let mut y = above;
        for text in &texts {
            layer.addSublayer(&text.paint(canvas, Rect::new(SIDE, y, wide, text.size.h)));
            y += text.size.h + APART;
        }
        Telling {
            layer,
            size: Size::new(wide.ceil() + 2.0 * SIDE, y - APART + above),
        }
    }

    pub fn fit(&self, size: Size, round: f64) {
        self.layer.setFrame(rect(size.at(0.0, 0.0)));
        self.layer.setCornerRadius(round);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::theme::Look;

    fn telling(about: &str, stops: &str) -> Telling {
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: Some(Duration::ZERO),
        };
        let notice = Notice {
            about: about.into(),
            stops: stops.into(),
            since: Instant::now(),
        };
        Telling::new(canvas, &notice)
    }

    #[test]
    fn it_is_as_high_as_its_lines_and_as_wide_as_the_longest() {
        let one = telling("Send \"Hi\" to Ana", "Say \"cancel\" to stop");
        assert_eq!(one.size.h, LINE + APART + 24.0, "each has its line");
        let same = telling("Send “Hi” to Ana.", "Say “cancel” to stop");
        assert_eq!(one.size, same.size, "with the signs of a printed text");
        let long = telling(
            &"Send all of it to Ana and to the others. ".repeat(9),
            "Say \"cancel\" to stop",
        );
        assert_eq!(long.size, Size::new(WIDEST + 2.0 * SIDE, LINE + APART + 3.0 * 24.0));
        let other = telling("Go", "Say \"never mind\" to stop it");
        assert!(other.size.w > one.size.w, "also when that is how to stop it");
    }
}
