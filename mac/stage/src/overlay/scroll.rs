//! A text that scrolls. Where there is more of it, it dissolves towards the
//! edge; its start and its end are whole.

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBorderType, NSClipView, NSScrollView, NSScrollerStyle, NSView};
use objc2_foundation::NSEdgeInsets;
#[cfg(any(test, feature = "testing"))]
use objc2_foundation::{NSPoint, NSRect};
use objc2_quartz_core::CAGradientLayer;

use crate::paint::{Canvas, at_once, cut, locate, rect};
use crate::theme::WHITE;

/// How much of the text dissolves, at each edge.
const SOFT: f64 = 42.0;
/// How well it is seen on that way, from the edge on.
const SEEN: [f64; 4] = [0.0, 0.18, 0.68, 1.0];
/// Around the bar, which ends over the round corner of the card.
const BAR: NSEdgeInsets = NSEdgeInsets {
    top: 2.0,
    left: 0.0,
    bottom: 14.0,
    right: 2.0,
};

define_class!(
    // SAFETY: it calls the original of the one method it changes.
    #[unsafe(super(NSScrollView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<CAGradientLayer>]
    /// It knows what of it is seen.
    pub(super) struct Scroll;

    impl Scroll {
        /// On a Mac with a mouse the bars of other apps take room of their own,
        /// and here the lines would break anew.
        #[unsafe(method(setScrollerStyle:))]
        fn set_scroller_style(&self, _style: NSScrollerStyle) {
            // SAFETY: with one of its values.
            unsafe { msg_send![super(self), setScrollerStyle: NSScrollerStyle::Overlay] }
        }

        /// AppKit says so each time the text has moved.
        #[unsafe(method(reflectScrolledClipView:))]
        fn has_moved(&self, clip: &NSClipView) {
            // SAFETY: with what it was called with.
            let () = unsafe { msg_send![super(self), reflectScrolledClipView: clip] };
            self.dissolve();
        }
    }
);

impl Scroll {
    pub fn new(main: MainThreadMarker, canvas: Canvas, area: Rect, text: &NSView) -> Retained<Scroll> {
        let around = Rect::new(0.0, 0.0, area.w, area.h);
        let seen = SEEN.into_iter().chain(SEEN.into_iter().rev());
        let seen: Vec<_> = seen.map(|share| WHITE.faded(share)).collect();
        let soft = canvas.gradient(around, &seen, (0.5, 0.0), (0.5, 1.0));
        let scroll = Scroll::alloc(main).set_ivars(soft);
        // SAFETY: a view is made with its frame.
        let scroll: Retained<Scroll> = unsafe { msg_send![super(scroll), initWithFrame: rect(area)] };
        scroll.setDrawsBackground(false);
        scroll.setBorderType(NSBorderType::NoBorder);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setHasVerticalScroller(true);
        scroll.setScrollerInsets(BAR);
        scroll.tile();
        scroll.setDocumentView(Some(text));
        scroll.setWantsLayer(true);
        if let Some(layer) = scroll.layer() {
            cut(&layer, scroll.ivars());
        }
        scroll.dissolve();
        scroll
    }

    fn dissolve(&self) {
        let shows = self.documentVisibleRect();
        let all = self.documentView().map_or(0.0, |text| text.frame().size.height);
        let below = all - shows.origin.y - shows.size.height;
        let places = places(shows.origin.y, below, shows.size.height);
        at_once(|| locate(self.ivars(), &places));
    }

    /// With so much of the text above what shows, or as much as there can be.
    #[cfg(any(test, feature = "testing"))]
    pub fn scroll(&self, above: f64) {
        let clip = self.contentView();
        let there = NSRect::new(NSPoint::new(0.0, above), clip.bounds().size);
        clip.scrollToPoint(clip.constrainBoundsRect(there).origin);
        self.reflectScrolledClipView(&clip);
    }

    /// What of it is seen, for a picture of it.
    #[cfg(any(test, feature = "testing"))]
    pub fn seen(&self) -> &CAGradientLayer {
        self.ivars()
    }
}

/// How far down each share of `SEEN` is, from the upper edge on and then to the
/// lower one. The less there is above or below, the less of the text dissolves.
fn places(above: f64, below: f64, high: f64) -> [f64; 8] {
    let [top, bottom] = [above, below].map(|more| more.clamp(0.0, SOFT) / high);
    std::array::from_fn(|n| match n {
        0..4 => n as f64 / 3.0 * top,
        _ => 1.0 - (7 - n) as f64 / 3.0 * bottom,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_dissolves_only_where_there_is_more_of_it() {
        let at = |above: f64, below: f64| {
            let places = places(above, below, 400.0);
            assert!(places.windows(2).all(|pair| pair[0] <= pair[1]), "{places:?}");
            [places[3], 1.0 - places[4]].map(|share| (share * 400.0).round())
        };
        assert_eq!(at(0.0, 300.0), [0.0, SOFT], "at its start");
        assert_eq!(at(150.0, 150.0), [SOFT, SOFT]);
        assert_eq!(at(300.0, 0.0), [SOFT, 0.0], "at its end");
        assert_eq!(at(12.0, 6.0), [12.0, 6.0], "less and less");
        assert_eq!(at(-30.0, 330.0), [0.0, SOFT], "pulled beyond it");
    }
}
