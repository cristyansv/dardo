//! What the agent does by itself and in how many seconds, under it how to stop
//! that, and a light around them that runs out.

use std::time::Instant;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::canvas::Canvas;
use super::fuse::Fuse;
use super::lines::Lines;
use super::place::rect;
use super::words::{Style, Words};
use crate::geometry::Size;
use crate::layout::{LINE, SIDE, WIDEST};
use crate::mood::Mood;
use crate::notice::Notice;
use crate::signs::signs;

/// More lines than that end in dots. How to stop it has its own.
const MOST_LINES: usize = 3;
/// Between the two: they are two sentences.
const APART: f64 = 4.0;
/// Before the seconds.
const BEFORE: f64 = 16.0;

pub(crate) struct Telling {
    pub layer: Retained<CALayer>,
    /// The words, which end where the glass does.
    inside: Retained<CALayer>,
    pub size: Size,
    canvas: Canvas,
    /// Where the seconds are, at the end of the first line.
    count: Rect,
    /// The one that shows.
    counted: Option<(u64, Retained<CALayer>)>,
    fuse: Fuse,
}

/// As they are counted down.
fn number(canvas: Canvas, count: u64) -> Words {
    Words::new(&count.to_string(), Style::Large, canvas.look.answer())
}

impl Telling {
    pub fn new(canvas: Canvas, notice: &Notice, is_right: bool) -> Telling {
        let texts = [notice.about.trim_end_matches('.'), &notice.stops];
        let ink = canvas.look.ink();
        let (most, _) = notice.wait.counts(notice.wait.since);
        let count = number(canvas, most).line(WIDEST);
        let widest = WIDEST - BEFORE - count.w;
        let texts = texts.map(|text| Lines::new(&signs(text), Style::Large, ink, widest, MOST_LINES));
        let wide = texts.iter().map(|text| text.size.w).fold(0.0, f64::max);
        let inside = canvas.group();
        inside.setMasksToBounds(true);
        let above = canvas.pixel((LINE - texts[0].pitch) / 2.0);
        let mut y = above;
        for text in &texts {
            inside.addSublayer(&text.paint(canvas, Rect::new(SIDE, y, wide, text.size.h)));
            y += text.size.h + APART;
        }
        let fuse = Fuse::new(canvas, Mood::Working, is_right);
        let layer = canvas.group();
        layer.addSublayer(&inside);
        layer.addSublayer(&fuse.layer);
        let count = Rect::new(SIDE + wide.ceil() + BEFORE, above, count.w.ceil(), count.h);
        Telling {
            layer,
            inside,
            size: Size::new(count.right() + SIDE, y - APART + above),
            canvas,
            count,
            counted: None,
            fuse,
        }
    }

    pub fn fit(&self, size: Size, round: f64) {
        self.inside.setFrame(rect(size.at(0.0, 0.0)));
        self.inside.setCornerRadius(round);
        self.fuse.fit(size, round);
    }

    /// Returns when the next second comes.
    pub fn show(&mut self, notice: &Notice, now: Instant) -> Option<Instant> {
        self.fuse.show(&notice.wait, now);
        let (count, next) = notice.wait.counts(now);
        if self.counted.as_ref().is_none_or(|(shown, _)| *shown != count) {
            let words = number(self.canvas, count);
            let size = words.line(self.count.w);
            // The others end where the first one does.
            let area = Rect::new(self.count.right() - size.w, self.count.y, size.w, size.h);
            let layer = self.canvas.line(&words, area);
            self.inside.addSublayer(&layer);
            if let Some((_, old)) = self.counted.replace((count, layer)) {
                old.removeFromSuperlayer();
            }
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::theme::Look;
    use crate::wait::Wait;

    fn telling(about: &str, stops: &str) -> Telling {
        shown(about, stops).0
    }

    fn shown(about: &str, stops: &str) -> (Telling, Notice) {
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
        (Telling::new(canvas, &notice, true), notice)
    }

    #[test]
    fn it_counts_the_seconds_at_the_end_of_its_first_line() {
        let (mut telling, notice) = shown("Send “Hi” to Ana", "Say “cancel” to stop");
        let start = notice.wait.since;
        // SAFETY: nobody else changes them.
        let layers = |telling: &Telling| unsafe { telling.inside.sublayers() }.unwrap().count();
        for (ms, count, next) in [(0, 3, Some(1000)), (1000, 2, Some(2000)), (2000, 1, None)] {
            let changes = telling.show(&notice, start + Duration::from_millis(ms));
            assert_eq!(changes.map(|next| (next - start).as_millis()), next);
            assert_eq!(telling.counted.as_ref().map(|(count, _)| *count), Some(count));
            assert_eq!(layers(&telling), 3, "its two lines and one number");
        }
        assert!(telling.count.right() + SIDE == telling.size.w && telling.count.y < LINE);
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
