//! Where the windows go. In AppKit's coordinates: the origin at the bottom left
//! of the first display, and y up.

use freefall_system::Point;
use objc2_app_kit::NSScreen;
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// What stays free above and below the tallest box: its arrow, or the room
/// under the menu bar, and its shadow.
const FREE: f64 = 48.0;
/// Between the menu bar and a box that floats.
const GAP: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub frame: NSRect,
    /// Without the menu bar and the Dock.
    pub visible: NSRect,
    /// Where the camera is.
    pub notch: Option<NSRect>,
}

/// Between what macOS leaves at its two sides.
fn notch(left: NSRect, right: NSRect) -> Option<NSRect> {
    let is_there = left.size.width > 0.0 && right.size.width > 0.0 && left.max().x < right.min().x;
    is_there.then(|| {
        let from = NSPoint::new(left.max().x, left.min().y.min(right.min().y));
        let size = NSSize::new(right.min().x - from.x, left.size.height.max(right.size.height));
        NSRect::new(from, size)
    })
}

/// Its edges count too: that is where a pointer stops.
fn has(area: NSRect, point: NSPoint) -> bool {
    let (min, max) = (area.min(), area.max());
    (min.x..=max.x).contains(&point.x) && (min.y..=max.y).contains(&point.y)
}

/// The middle of its lower edge, as the rest of the Mac counts: from the top
/// of the first display.
pub fn below(icon: NSRect, all: &[Display]) -> Option<Point> {
    let first = all.first()?.frame;
    Some(Point::new(icon.mid().x, first.max().y - icon.min().y))
}

impl Display {
    pub fn of(screen: &NSScreen) -> Display {
        Display {
            frame: screen.frame(),
            visible: screen.visibleFrame(),
            notch: notch(screen.auxiliaryTopLeftArea(), screen.auxiliaryTopRightArea()),
        }
    }

    /// The one the pointer is on, or else the first.
    pub fn at(pointer: NSPoint, all: &[Display]) -> Option<&Display> {
        let under = all.iter().find(|display| has(display.frame, pointer));
        under.or(all.first())
    }

    /// Whether a box can hang from this icon. macOS puts one behind the
    /// notch, or off the display, when the menu bar is full.
    pub fn shows(&self, icon: NSRect) -> bool {
        let is_clear = |notch: NSRect| icon.max().x <= notch.min().x || notch.max().x <= icon.min().x;
        icon.size.width > 0.0 && has(self.frame, icon.mid()) && self.notch.is_none_or(is_clear)
    }

    /// A taller box scrolls.
    pub fn tallest(&self) -> f64 {
        (self.visible.size.height - FREE).floor().max(0.0)
    }

    /// Where a box of this size floats.
    pub fn under_the_menu_bar(&self, size: NSSize) -> NSRect {
        let x = (self.visible.mid().x - size.width / 2.0).round();
        let y = (self.visible.max().y - GAP - size.height).round();
        self.inside(NSRect::new(NSPoint::new(x, y), size))
    }

    /// Moved no more than it takes. One that is too tall loses its lower end:
    /// where one writes is at the top.
    pub fn inside(&self, box_: NSRect) -> NSRect {
        let (min, max) = (self.visible.min(), self.visible.max());
        let width = box_.size.width.min(self.visible.size.width);
        let height = box_.size.height.min(self.visible.size.height);
        // Not `clamp`: rounding can turn the limits around for a box as large
        // as the room, and then it panics.
        let x = box_.min().x.min(max.x - width).max(min.x);
        let top = box_.max().y.min(max.y).max(min.y + height);
        NSRect::new(NSPoint::new(x, top - height), NSSize::new(width, height))
    }

    /// Up to a point of what a display with a scale of its own rounds.
    pub fn holds(&self, box_: NSRect) -> bool {
        let inside = self.inside(box_);
        let is_near = |a: f64, b: f64| (a - b).abs() <= 1.0;
        is_near(inside.min().x, box_.min().x)
            && is_near(inside.max().y, box_.max().y)
            && is_near(inside.size.width, box_.size.width)
            && is_near(inside.size.height, box_.size.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    fn display(frame: NSRect, visible: NSRect) -> Display {
        let notch = None;
        Display { frame, visible, notch }
    }

    /// 1920 x 1080, with a Dock.
    fn full_hd() -> Display {
        display(rect(0.0, 0.0, 1920.0, 1080.0), rect(0.0, 70.0, 1920.0, 985.0))
    }

    /// A MacBook with a camera in its menu bar.
    fn macbook() -> Display {
        Display {
            notch: notch(rect(0.0, 950.0, 680.0, 32.0), rect(832.0, 950.0, 680.0, 32.0)),
            ..display(rect(0.0, 0.0, 1512.0, 982.0), rect(0.0, 60.0, 1512.0, 890.0))
        }
    }

    /// Above the first one, without a Dock.
    fn above() -> Display {
        display(
            rect(-320.0, 1080.0, 2560.0, 1440.0),
            rect(-320.0, 1080.0, 2560.0, 1415.0),
        )
    }

    #[test]
    fn the_notch_is_between_what_is_left_of_the_menu_bar() {
        assert_eq!(macbook().notch, Some(rect(680.0, 950.0, 152.0, 32.0)));
        assert_eq!(notch(NSRect::ZERO, NSRect::ZERO), None);
    }

    #[test]
    fn it_hangs_only_from_an_icon_that_can_be_seen() {
        let icon = |x: f64| rect(x, 952.0, 24.0, 24.0);
        assert!(macbook().shows(icon(1200.0)));
        assert!(!macbook().shows(icon(760.0)), "behind the notch");
        assert!(!macbook().shows(icon(-40.0)), "it did not fit");
        assert!(!macbook().shows(NSRect::ZERO));
        assert!(full_hd().shows(rect(760.0, 1056.0, 24.0, 24.0)));
    }

    #[test]
    fn the_rest_of_the_mac_counts_from_the_top() {
        let all = [full_hd(), above()];
        let on = |y: f64| below(rect(1200.0, y, 24.0, 24.0), &all);
        assert_eq!(on(1056.0), Some(Point::new(1212.0, 24.0)));
        assert_eq!(on(2496.0), Some(Point::new(1212.0, -1416.0)), "above the first one");
        assert_eq!(below(rect(1200.0, 1056.0, 24.0, 24.0), &[]), None);
    }

    #[test]
    fn it_floats_under_the_menu_bar_and_fits() {
        for (display, tallest, expected) in [
            (full_hd(), 937.0, rect(780.0, 435.0, 360.0, 608.0)),
            (macbook(), 842.0, rect(576.0, 330.0, 360.0, 608.0)),
            (above(), 1367.0, rect(780.0, 1875.0, 360.0, 608.0)),
        ] {
            assert_eq!(display.tallest(), tallest);
            assert_eq!(display.under_the_menu_bar(NSSize::new(360.0, 608.0)), expected);
            let tall = display.under_the_menu_bar(NSSize::new(360.0, tallest));
            assert!(display.holds(tall));
            assert_eq!(tall.max().y, display.visible.max().y - 12.0);
        }
    }

    #[test]
    fn it_is_moved_no_more_than_it_takes() {
        let display = full_hd();
        for (name, box_, expected) in [
            (
                "in the menu bar",
                rect(1500.0, 380.0, 360.0, 700.0),
                rect(1500.0, 355.0, 360.0, 700.0),
            ),
            (
                "past the edge",
                rect(1700.0, 300.0, 360.0, 600.0),
                rect(1560.0, 300.0, 360.0, 600.0),
            ),
            (
                "too tall",
                rect(780.0, 0.0, 360.0, 1200.0),
                rect(780.0, 70.0, 360.0, 985.0),
            ),
        ] {
            assert!(!display.holds(box_), "{name}");
            assert_eq!(display.inside(box_), expected, "{name}");
            assert!(display.holds(expected), "{name}");
        }
        assert!(
            display.holds(rect(780.0, 447.5, 360.0, 608.0)),
            "rounded by the display"
        );
        assert!(!display.holds(rect(780.0, 449.0, 360.0, 608.0)));
    }

    #[test]
    fn it_opens_on_the_display_with_the_pointer() {
        let all = [full_hd(), above()];
        for (name, x, y, expected) in [
            ("on the upper one", 100.0, 2000.0, above()),
            ("on the first one", 500.0, 500.0, full_hd()),
            ("in the corner", -320.0, 2520.0, above()),
            ("nowhere", 5000.0, 5000.0, full_hd()),
        ] {
            assert_eq!(Display::at(NSPoint::new(x, y), &all), Some(&expected), "{name}");
        }
        assert_eq!(Display::at(NSPoint::ZERO, &[]), None);
    }
}
