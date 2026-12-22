//! What the agent does by itself, under it how to stop that, and a light
//! around them that runs out.

use std::time::Instant;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::canvas::Canvas;
use super::fuse::Fuse;
use super::lines::Lines;
use super::place::rect;
use super::words::Style;
use crate::geometry::Size;
use crate::layout::{LINE, SIDE, WIDEST};
use crate::mood::Mood;
use crate::notice::Notice;
use crate::signs::signs;

/// More lines than that end in dots. How to stop it has its own.
const MOST_LINES: usize = 3;
/// Between the two: they are two sentences.
const APART: f64 = 4.0;

pub(crate) struct Telling {
    pub layer: Retained<CALayer>,
    /// The words, which end where the glass does.
    inside: Retained<CALayer>,
    pub size: Size,
    fuse: Fuse,
}

impl Telling {
    pub fn new(canvas: Canvas, notice: &Notice, is_right: bool) -> Telling {
        let texts = [notice.about.trim_end_matches('.'), &notice.stops];
        let ink = canvas.look.ink();
        let texts = texts.map(|text| Lines::new(&signs(text), Style::Large, ink, WIDEST, MOST_LINES));
        let wide = texts.iter().map(|text| text.size.w).fold(0.0, f64::max);
        let inside = canvas.group();
        inside.setMasksToBounds(true);
        let above = (LINE - texts[0].pitch) / 2.0;
        let mut y = above;
        for text in &texts {
            inside.addSublayer(&text.paint(canvas, Rect::new(SIDE, y, wide, text.size.h)));
            y += text.size.h + APART;
        }
        let fuse = Fuse::new(canvas, Mood::Working, is_right);
        let layer = canvas.group();
        layer.addSublayer(&inside);
        layer.addSublayer(&fuse.layer);
        Telling {
            layer,
            inside,
            size: Size::new(wide.ceil() + 2.0 * SIDE, y - APART + above),
            fuse,
        }
    }

    pub fn fit(&self, size: Size, round: f64) {
        self.inside.setFrame(rect(size.at(0.0, 0.0)));
        self.inside.setCornerRadius(round);
        self.fuse.fit(size, round);
    }

    pub fn show(&mut self, notice: &Notice, now: Instant) {
        self.fuse.show(&notice.wait, now);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::theme::Look;
    use crate::wait::Wait;

    fn telling(about: &str, stops: &str) -> Telling {
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: Some(Duration::ZERO),
        };
        let notice = Notice {
            about: about.into(),
            stops: stops.into(),
            wait: Wait::new(Duration::from_secs(3), Instant::now()),
        };
        Telling::new(canvas, &notice, true)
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
