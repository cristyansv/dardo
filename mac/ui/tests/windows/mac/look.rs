//! What is in a view.

use objc2::DowncastTarget;
use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSView};
use objc2_foundation::{NSPoint, NSRect, NSString};

/// Itself too.
pub fn each(view: &NSView, tell: &mut dyn FnMut(&NSView)) {
    tell(view);
    view.subviews().iter().for_each(|view| each(&view, tell));
}

fn all(view: &NSView) -> Vec<Retained<NSView>> {
    let mut all = vec![];
    each(view, &mut |view| all.push(view.into()));
    all
}

fn is_named(view: &NSView, name: &str) -> bool {
    view.accessibilityLabel().is_some_and(|label| label.to_string() == name)
}

pub fn has(view: &NSView, name: &str) -> bool {
    all(view).iter().any(|view| is_named(view, name))
}

/// The one of that kind that is spoken of with this name.
pub fn named<T: DowncastTarget>(view: &NSView, name: &str) -> Retained<T> {
    let named = all(view).into_iter().filter(|view| is_named(view, name));
    let mut found = named.filter_map(|view| view.downcast::<T>().ok());
    found.next().unwrap_or_else(|| panic!("no {name:?}"))
}

/// The one that has these words, and is not one to press.
pub fn saying(view: &NSView, words: &str) -> Retained<NSView> {
    let says = |view: &Retained<NSView>| {
        let value = view
            .accessibilityValue()
            .and_then(|value| value.downcast::<NSString>().ok());
        value.is_some_and(|value| value.to_string() == words)
    };
    let said = all(view).into_iter().find(says);
    said.unwrap_or_else(|| panic!("nothing says {words:?}"))
}

/// How far to the right in the window it has ink.
pub fn ends(view: &NSView) -> f64 {
    let area = view.bounds();
    let picture = view.bitmapImageRepForCachingDisplayInRect(area).expect("it has a size");
    view.cacheDisplayInRect_toBitmapImageRep(area, &picture);
    let (columns, lines) = (picture.pixelsWide(), picture.pixelsHigh());
    let has_ink = |column: &isize| {
        let colors = (0..lines).filter_map(|line| picture.colorAtX_y(*column, line));
        colors.into_iter().any(|color| color.alphaComponent() > 0.5)
    };
    let last = (0..columns).rev().find(has_ink).expect("it draws something");
    let end = NSPoint::new((last + 1) as f64 / columns as f64 * area.size.width, 0.0);
    view.convertPoint_toView(end, None).x
}

/// The most ink that there is in a part of it, from 0 to 1.
pub fn ink(view: &NSView, part: NSRect) -> f64 {
    let picture = view.bitmapImageRepForCachingDisplayInRect(part).expect("it has a size");
    view.cacheDisplayInRect_toBitmapImageRep(part, &picture);
    let (columns, lines) = (picture.pixelsWide(), picture.pixelsHigh());
    let places = (0..columns).flat_map(|column| (0..lines).map(move |line| (column, line)));
    let colors = places.filter_map(|(column, line)| picture.colorAtX_y(column, line));
    colors.map(|color| color.alphaComponent()).fold(0.0, f64::max)
}

/// The first one of that kind.
pub fn first<T: DowncastTarget>(view: &NSView) -> Retained<T> {
    let mut found = all(view).into_iter().filter_map(|view| view.downcast::<T>().ok());
    found.next().expect("one of that kind")
}
