//! What is in a view.

use objc2::DowncastTarget;
use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSTextField, NSView};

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

/// All the labels.
pub fn words(view: &NSView) -> Vec<String> {
    let labels = all(view)
        .into_iter()
        .filter_map(|view| view.downcast::<NSTextField>().ok());
    labels.map(|label| label.stringValue().to_string()).collect()
}
