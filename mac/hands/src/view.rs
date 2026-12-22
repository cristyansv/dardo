//! What scrolls at a place of an app, and what can be seen of it.

use std::collections::VecDeque;

use freefall_system::{Attribute, Facts, Handle, Point, Rect};

const AREA: &str = "AXScrollArea";
pub const PAGE: &str = "AXWebArea";

/// How far up from an element to look: pages are deep.
pub const DEEP: usize = 64;

/// The most elements of a window to look at.
const MOST: usize = 300;

/// Chrome says of what is out of view only on which side it is: it lies at
/// that edge, and is no higher than this.
const A_PIXEL: f64 = 1.0;

pub fn is_in_view(area: Rect) -> bool {
    area.h > A_PIXEL
}

pub struct View {
    pub what: Handle,
    pub seen: Rect,
}

impl View {
    /// Where nothing scrolls, as on a tab of a browser, it is the largest one
    /// of the window there. `None`: the app does not say.
    pub fn at(app: &Handle, place: Point) -> Option<View> {
        // The first answer is quick, and good enough for most apps.
        let there = app.at(place).and_then(View::around);
        there
            .or_else(|| View::around(app.under(place)?))
            .or_else(|| View::around(largest(app, place)?))
    }

    /// The nearest that scrolls, less what the ones around it hide.
    fn around(element: Handle) -> Option<View> {
        let mut view: Option<View> = None;
        for (what, facts) in element.outwards().take(DEEP) {
            let Some(area) = facts.area.filter(|_| scrolls(&what, &facts)) else {
                continue;
            };
            view = Some(match view {
                None => View { what, seen: area },
                // A film or an ad in a page is a page too, and has nothing to scroll.
                Some(inner) if 2.0 * inner.seen.h < area.h && is_page(&inner.what) => View { what, seen: area },
                Some(inner) => View {
                    seen: inner.seen.common(area).unwrap_or(inner.seen),
                    ..inner
                },
            });
        }
        view
    }
}

fn is_page(element: &Handle) -> bool {
    element.text("AXRole").as_deref() == Some(PAGE)
}

/// Up and down: a shelf that only goes sideways leaves that to what is around
/// it.
fn scrolls(element: &Handle, facts: &Facts) -> bool {
    let has = |bar| element.element(bar).is_some();
    match &*facts.role {
        PAGE => true,
        AREA => has("AXVerticalScrollBar") || !has("AXHorizontalScrollBar"),
        _ => false,
    }
}

fn largest(app: &Handle, place: Point) -> Option<Handle> {
    let is_there = |facts: &Facts| facts.area.is_some_and(|area| area.contains(place));
    let mut left: VecDeque<Handle> = app.windows().into();
    left.retain(|window| window.facts().is_some_and(|facts| is_there(&facts)));
    let mut best: Option<(Handle, f64)> = None;
    for _ in 0..MOST {
        let Some(element) = left.pop_front() else { break };
        let Some((facts, children)) = element.facts_and("AXChildren") else {
            continue;
        };
        let surface = facts.area.map_or(0.0, Rect::surface);
        if !scrolls(&element, &facts) {
            left.extend(children.and_then(Attribute::elements).unwrap_or_default());
        } else if best.as_ref().is_none_or(|(_, most)| surface > *most) {
            best = Some((element, surface));
        }
    }
    best.map(|(element, _)| element)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_system::testing::FakeElement;

    use super::*;

    fn element(role: &str, y: f64, h: f64) -> Arc<FakeElement> {
        FakeElement::new(role).placed(Rect::new(100.0, y, 600.0, h))
    }

    /// Of the innermost one of these at that height, each of them in the next.
    fn seen(nested: &[(&str, f64, f64)], at: f64) -> Option<Rect> {
        let mut nested = nested.iter().map(|(role, y, h)| element(role, *y, *h));
        let first = nested.next().unwrap();
        let window = nested.fold(first, |inner, outer| outer.around(&[inner]));
        view(&[window], at).map(|view| view.seen)
    }

    fn view(windows: &[Arc<FakeElement>], at: f64) -> Option<View> {
        let app = FakeElement::new("AXApplication").placed(Rect::new(0.0, 0.0, 1440.0, 900.0));
        let listed = windows.iter().map(|window| window.clone() as Handle).collect();
        let app: Handle = app.around(windows).with("AXWindows", Attribute::Elements(listed));
        View::at(&app, Point::new(300.0, at))
    }

    const WINDOW: (&str, f64, f64) = ("AXWindow", 100.0, 700.0);

    #[test]
    fn it_is_what_the_window_shows_of_a_page() {
        let shown = Some(Rect::new(100.0, 200.0, 600.0, 600.0));
        let text = ("AXStaticText", 400.0, 20.0);
        let chrome = [text, (PAGE, 200.0, 600.0), ("AXGroup", 200.0, 600.0), WINDOW];
        assert_eq!(seen(&chrome, 405.0), shown);
        // The page is as long as it is, and begins above what can be seen.
        let safari = [text, (PAGE, -900.0, 5000.0), (AREA, 200.0, 600.0), WINDOW];
        assert_eq!(seen(&safari, 405.0), shown);
    }

    #[test]
    fn a_small_page_in_a_page_leaves_the_scrolling_to_it() {
        let page = [(PAGE, -900.0, 5000.0), (AREA, 200.0, 600.0), WINDOW];
        let with = |h| [&[(PAGE, 300.0, h), (AREA, 300.0, h)][..], &page].concat();
        assert_eq!(seen(&with(250.0), 405.0).unwrap().h, 600.0, "an ad");
        let in_chrome = |h| [(PAGE, 300.0, h), (PAGE, 200.0, 600.0), WINDOW];
        assert_eq!(seen(&in_chrome(250.0), 405.0).unwrap().h, 600.0);
        assert_eq!(seen(&in_chrome(450.0), 405.0).unwrap().h, 450.0, "an app in a frame");
        let field = [(AREA, 300.0, 100.0), (AREA, 200.0, 600.0), WINDOW];
        assert_eq!(seen(&field, 350.0).unwrap().h, 100.0, "no page: it scrolls itself");
    }

    #[test]
    fn a_shelf_that_goes_sideways_is_not_what_scrolls() {
        let bar = || Attribute::Element(FakeElement::new("AXScrollBar"));
        let shelf = |vertical| {
            let shelf = element(AREA, 300.0, 150.0).with("AXHorizontalScrollBar", bar());
            let shelf = if vertical {
                shelf.with("AXVerticalScrollBar", bar())
            } else {
                shelf
            };
            let window = element("AXWindow", 100.0, 700.0).around(&[element(AREA, 150.0, 650.0).around(&[shelf])]);
            view(&[window], 350.0).unwrap().seen.h
        };
        assert_eq!((shelf(false), shelf(true)), (650.0, 150.0));
    }

    #[test]
    fn where_nothing_scrolls_it_is_the_largest_of_that_window() {
        let window = |inside: &[Arc<FakeElement>]| element("AXWindow", 100.0, 700.0).around(inside);
        let tab = element("AXButton", 100.0, 40.0);
        let list = FakeElement::new(AREA).placed(Rect::new(100.0, 200.0, 100.0, 600.0));
        let text = FakeElement::new(AREA).placed(Rect::new(200.0, 200.0, 500.0, 600.0));
        let around = |inside: &[Arc<FakeElement>]| element("AXSplitGroup", 200.0, 600.0).around(inside);
        let both = window(&[tab.clone(), around(&[list, text.clone()])]);
        let found = view(std::slice::from_ref(&both), 110.0).unwrap();
        assert!(found.what.is(&*text));
        let far = element("AXWindow", 100.0, 700.0).placed(Rect::new(900.0, 100.0, 300.0, 700.0));
        assert!(
            view(&[window(&[tab]), far.around(&[text])], 110.0).is_none(),
            "another window"
        );
    }
}
