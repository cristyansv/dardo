//! Each window with all that can be in it.

use std::rc::Rc;

use freefall_app::{Shortcut, View};
use freefall_ui::testing::{Own, Shown, Step, Window, Windows, samples};
use objc2::{ClassType, MainThreadMarker};
use objc2_app_kit::{NSAccessibility, NSControl, NSImageView, NSScreen, NSScroller, NSTextField, NSWindow};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};

use super::look;

type Case = (Window, Shown, View);

/// Those that have only our words. The user's are cut when they are long.
fn ours() -> Vec<Case> {
    let steps = [samples::installed(), samples::without_a_key(), samples::blind()];
    let steps = steps
        .iter()
        .flat_map(|view| Step::ALL.map(|step| (Window::FirstSteps, Shown::Step(step), view.clone())));
    let settings = (Window::Settings, Shown::Settings, samples::used());
    [settings].into_iter().chain(steps).collect()
}

/// Lays out one after the other, and collects what is wrong with each.
fn wrong(cases: Vec<Case>, is_wrong: fn(&NSWindow, &NSControl) -> bool, mtm: MainThreadMarker) -> Vec<String> {
    let windows = Windows::new(Rc::new(|_| {}), Rc::new(|| {}), mtm);
    let mut own = samples::own();
    let mut all = vec![];
    for (window, shown, view) in cases {
        if let Shown::Step(step) = shown {
            own.step = step;
        }
        let window = &windows.frame(window).window;
        windows.show(shown.content(&view, &own), true);
        let page = window.contentView().expect("a window has one");
        page.layoutSubtreeIfNeeded();
        look::each(&page, &mut |view| {
            let control = view.downcast_ref::<NSControl>();
            let control = control.filter(|control| !control.isKindOfClass(NSScroller::class()));
            if let Some(control) = control.filter(|control| is_wrong(window, control)) {
                all.push(format!("{shown:?}: {control:?} {:?}", control.stringValue()));
            }
        });
    }
    all
}

/// Words that are only there to read.
fn label(control: &NSControl) -> Option<&NSTextField> {
    let words = control.downcast_ref::<NSTextField>();
    words.filter(|words| !words.isEditable())
}

pub fn nothing_is_cut_off(mtm: MainThreadMarker) {
    let is_cut = |window: &NSWindow, control: &NSControl| {
        let room = window.contentLayoutRect();
        let place = control.convertRect_toView(control.bounds(), None);
        let is_inside = place.min().x >= room.min().x
            && place.min().y >= room.min().y
            && place.max().x <= room.max().x
            && place.max().y <= room.max().y;
        let is_short = label(control).is_some_and(|label| {
            let cell = label.cell().expect("it has one");
            let width = if cell.wraps() { place.size.width } else { f64::MAX };
            let needed = cell.cellSizeForBounds(NSRect::new(NSPoint::ZERO, NSSize::new(width, f64::MAX)));
            needed.width > place.size.width + 0.5 || needed.height > place.size.height + 0.5
        });
        !is_inside || is_short
    };
    let cut = wrong(ours(), is_cut, mtm);
    assert!(cut.is_empty(), "{cut:#?}");
}

pub fn everything_one_can_use_has_a_name_to_be_spoken(mtm: MainThreadMarker) {
    let is_nameless = |_: &NSWindow, control: &NSControl| {
        let is_to_look_at = label(control).is_some() || control.downcast_ref::<NSImageView>().is_some();
        let name = control.accessibilityLabel();
        !is_to_look_at && name.is_none_or(|name| name.is_empty())
    };
    let mut cases = ours();
    cases.push((Window::History, Shown::History, samples::used()));
    let nameless = wrong(cases, is_nameless, mtm);
    assert!(nameless.is_empty(), "{nameless:#?}");
}

pub fn the_settings_are_as_high_as_their_page(mtm: MainThreadMarker) {
    let windows = Windows::new(Rc::new(|_| {}), Rc::new(|| {}), mtm);
    let window = &windows.frame(Window::Settings).window;
    let show = |own: &Own| {
        windows.show(Shown::Settings.content(&samples::used(), own), true);
        window.frame()
    };
    let mut own = samples::own();
    let usual = show(&own);
    own.keyboard.taken = vec![Shortcut::talk()];
    let taller = show(&own);
    assert!(taller.size.height > usual.size.height);
    assert_eq!(taller.max().y, usual.max().y, "its upper edge stays there");

    own.keyboard.taken.clear();
    show(&own);
    let screen = NSScreen::screens(mtm)
        .firstObject()
        .expect("a Mac with a screen")
        .visibleFrame();
    window.setFrameOrigin(NSPoint::new(100.0, screen.min().y + 5.0));
    own.keyboard.taken = vec![Shortcut::talk()];
    assert_eq!(
        show(&own).min().y,
        screen.min().y,
        "it goes up when there is none below"
    );
}
