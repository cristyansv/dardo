//! What scrolls. Where there is more of it, it dissolves towards the edge; its
//! start and its end are whole.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSClipView, NSScrollView, NSScrollerStyle, NSView};
#[cfg(any(test, feature = "testing"))]
use objc2_foundation::NSPoint;
use objc2_foundation::{NSArray, NSEdgeInsets, NSRect, NSSize};
use objc2_quartz_core::CAGradientLayer;

use crate::paint::{at_once, colour, cut, locate};
use crate::theme::WHITE;

/// How much of it dissolves, at each edge.
const SOFT: f64 = 42.0;
/// How well it is seen on that way, from the edge on.
const SEEN: [f64; 4] = [0.0, 0.18, 0.68, 1.0];
/// Around the bar, which ends over the round corner of what it is on.
const BAR: NSEdgeInsets = NSEdgeInsets {
    top: 2.0,
    left: 0.0,
    bottom: 14.0,
    right: 2.0,
};

define_class!(
    // SAFETY: it calls the originals of the methods it changes.
    #[unsafe(super(NSScrollView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<CAGradientLayer>]
    /// It knows what of it is seen.
    pub struct Scroll;

    impl Scroll {
        /// On a Mac with a mouse the bars of other apps take room of their own,
        /// and here lines would break anew.
        #[unsafe(method(setScrollerStyle:))]
        fn set_scroller_style(&self, _style: NSScrollerStyle) {
            // SAFETY: with one of its values.
            unsafe { msg_send![super(self), setScrollerStyle: NSScrollerStyle::Overlay] }
        }

        /// AppKit says so each time what is in it has moved or grown.
        #[unsafe(method(reflectScrolledClipView:))]
        fn has_moved(&self, clip: &NSClipView) {
            // SAFETY: with what it was called with.
            let () = unsafe { msg_send![super(self), reflectScrolledClipView: clip] };
            self.dissolve();
        }
    }
);

impl Scroll {
    /// As large as this for now.
    pub fn new(what: &NSView, main: MainThreadMarker) -> Retained<Scroll> {
        let scroll = Scroll::alloc(main).set_ivars(soft());
        // SAFETY: a view is made with its frame.
        let scroll: Retained<Scroll> = unsafe { msg_send![super(scroll), initWithFrame: what.frame()] };
        scroll.setDrawsBackground(false);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setScrollerInsets(BAR);
        scroll.tile();
        scroll.setDocumentView(Some(what));
        scroll.setWantsLayer(true);
        if let Some(layer) = scroll.layer() {
            cut(&layer, scroll.ivars());
        }
        scroll.dissolve();
        scroll
    }

    fn dissolve(&self) {
        let shows = self.documentVisibleRect();
        let NSSize { width, height } = self.bounds().size;
        if height <= 0.0 {
            return;
        }
        let all = self.documentView().map_or(0.0, |what| what.frame().size.height);
        let below = all - shows.origin.y - shows.size.height;
        at_once(|| {
            self.ivars()
                .setFrame(NSRect::new(NSRect::ZERO.origin, NSSize::new(width, height)));
            locate(self.ivars(), &places(shows.origin.y, below, height));
        });
    }

    /// With so much of it above what shows, or as much as there can be.
    #[cfg(any(test, feature = "testing"))]
    pub fn scroll(&self, above: f64) {
        let clip = self.contentView();
        let there = NSRect::new(NSPoint::new(0.0, above), clip.bounds().size);
        clip.scrollToPoint(clip.constrainBoundsRect(there).origin);
        self.reflectScrolledClipView(&clip);
    }

    /// What of it is seen, for a picture of it.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn seen(&self) -> &CAGradientLayer {
        self.ivars()
    }

    /// How well a line of it is seen that is so far down in what shows.
    #[cfg(any(test, feature = "testing"))]
    pub fn seen_at(&self, down: f64) -> f64 {
        let high = self.bounds().size.height;
        let shows = self.documentVisibleRect();
        let all = self.documentView().map_or(0.0, |what| what.frame().size.height);
        let below = all - shows.origin.y - shows.size.height;
        let places = places(shows.origin.y, below, high);
        let seen = SEEN.into_iter().chain(SEEN.into_iter().rev());
        let (at, stops) = (down / high, places.into_iter().zip(seen).collect::<Vec<_>>());
        let between = stops.windows(2).find(|pair| pair[0].0 < pair[1].0 && at <= pair[1].0);
        between.map_or(1.0, |pair| {
            let [(from, first), (to, second)] = [pair[0], pair[1]];
            first + (second - first) * ((at - from) / (to - from)).clamp(0.0, 1.0)
        })
    }
}

/// From the upper edge to the lower one.
fn soft() -> Retained<CAGradientLayer> {
    let soft = CAGradientLayer::layer();
    let seen = SEEN.into_iter().chain(SEEN.into_iter().rev());
    let seen: Vec<_> = seen.map(|share| colour(WHITE.faded(share))).collect();
    let seen: Vec<&AnyObject> = seen.iter().map(|share| (**share).as_ref()).collect();
    // SAFETY: a gradient takes colours of Core Graphics.
    unsafe { soft.setColors(Some(&NSArray::from_slice(&seen))) };
    soft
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
