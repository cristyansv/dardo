//! A text of a few lines, one under the other.

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::canvas::Canvas;
use super::place::rect;
use super::words::{Style, Words};
use crate::breaking::balanced;
use crate::colour::Colour;
use crate::geometry::Size;

pub(crate) struct Lines {
    lines: Vec<Words>,
    /// From one to the next.
    pub pitch: f64,
    pub size: Size,
}

impl Lines {
    /// None is longer than `widest`. The last of the `most` there can be has
    /// all the rest, and shows as much of it as it can.
    pub fn new(text: &str, style: Style, ink: Colour, widest: f64, most: usize) -> Lines {
        let words = |text: &str| Words::new(text, style, ink);
        let mut lines = balanced(text, widest, |text, room| words(text).lines(room));
        let rest = lines.split_off(lines.len().min(most.max(1)).saturating_sub(1)).concat();
        lines.push(rest);
        let lines: Vec<Words> = lines.iter().map(|line| words(line.trim_end())).collect();
        let wide = lines.iter().map(|line| line.line(widest).w).fold(0.0, f64::max);
        let pitch = style.letters().pitch;
        Lines {
            size: Size::new(wide, lines.len() as f64 * pitch),
            pitch,
            lines,
        }
    }

    /// `area`: the room for it, which can be wider than it is.
    pub fn paint(&self, canvas: Canvas, area: Rect) -> Retained<CALayer> {
        let layer = canvas.group();
        layer.setFrame(rect(canvas.sharp(area)));
        for (n, line) in self.lines.iter().enumerate() {
            let size = line.line(self.size.w);
            // What is read from the right begins there.
            let left = if line.typeset().is_from_right() {
                area.w - size.w
            } else {
                0.0
            };
            layer.addSublayer(&canvas.line(line, size.at(left, n as f64 * self.pitch)));
        }
        layer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WHITE;

    #[test]
    fn it_is_as_high_as_its_lines_and_none_is_much_shorter() {
        let set = |text: &str, most: usize| Lines::new(text, Style::Large, WHITE, 340.0, most);
        let one = set("Press Send?", 3);
        assert_eq!((one.lines.len(), one.size.h), (1, 24.0));
        let two = set("Move 214 messages from last year to the bin?", 3);
        assert_eq!((two.lines.len(), two.size.h), (2, 48.0));
        let widths: Vec<f64> = two.lines.iter().map(|line| line.line(340.0).w).collect();
        assert!(widths[1] > 0.7 * widths[0], "{widths:?}");
        let long = set(&"Move the messages from last year to the bin. ".repeat(9), 3);
        assert_eq!((long.lines.len(), long.size), (3, Size::new(340.0, 72.0)));
        assert_eq!(set("", 3).size, Size::new(0.0, 24.0));
    }
}
