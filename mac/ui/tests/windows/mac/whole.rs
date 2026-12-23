//! Each window with all that can be in it.

use std::rc::Rc;

use freefall_app::View;
use freefall_protocol::brain::Tokens;
use freefall_ui::testing::{Own, Shown, Window, Windows, samples};
use objc2::{ClassType, MainThreadMarker};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControl, NSPopUpButton, NSScreen, NSScroller, NSStackView, NSView, NSWindow,
};
use objc2_foundation::{NSObjectProtocol, NSPoint};

use super::look;
use super::stage::Mac;

type Case = (Window, Shown, View);

/// Those that have only our words. The user's are cut when they are long.
fn ours() -> Vec<Case> {
    let steps = [
        samples::installed(),
        samples::allowing(),
        samples::refused(),
        samples::stale(),
        samples::ready(),
    ];
    let steps = steps.map(|view| (Window::FirstSteps, Shown::FirstSteps, view));
    let settings = [
        samples::used(),
        samples::recorded(),
        samples::with_keys("option+space"),
        // The widest that there can be.
        samples::with_keys("option+shift+forwarddelete"),
        samples::with_keys("control+option+shift+cmd+space"),
    ];
    let settings = settings.map(|view| (Window::Settings, Shown::Settings, view));
    let words = samples::with_words(&["STAGE", "Supabase"]);
    let words = (Window::MyWords, Shown::MyWords, words);
    settings.into_iter().chain([words]).chain(steps).collect()
}

/// Lays out one after the other, and collects what is wrong with each.
fn wrong(cases: Vec<Case>, is_wrong: fn(&NSWindow, &NSView) -> bool, mtm: MainThreadMarker) -> Vec<String> {
    let windows = Windows::new(Rc::new(|_| {}), Rc::new(|| {}), mtm);
    let own = samples::own();
    let mut all = vec![];
    for (window, shown, view) in cases {
        let window = &windows.frame(window).window;
        windows.show(shown.content(&view, &own), true);
        let page = window.contentView().expect("a window has one");
        page.layoutSubtreeIfNeeded();
        look::each(&page, &mut |view| {
            if !view.isHiddenOrHasHiddenAncestor() && is_wrong(window, view) {
                all.push(format!("{shown:?}: {view:?} {:?}", view.accessibilityLabel()));
            }
        });
    }
    all
}

pub fn nothing_is_cut_off(mtm: MainThreadMarker) {
    let is_cut = |_: &NSWindow, view: &NSView| {
        // Words that are cut can be read whole under the pointer. A row says
        // more of itself there.
        if view.toolTip().is_some() && view.downcast_ref::<NSStackView>().is_none() {
            return true;
        }
        let Some(button) = view.downcast_ref::<NSButton>() else {
            return false;
        };
        // One in a list of many has its own words, of the user or of a Mac.
        let is_menu = button.downcast_ref::<NSPopUpButton>().is_some();
        !is_menu && button.intrinsicContentSize().width > button.frame().size.width + 0.5
    };
    let cut = wrong(ours(), is_cut, mtm);
    assert!(cut.is_empty(), "{cut:#?}");
}

pub fn the_most_that_a_day_can_use_fits_in_the_menu(mtm: MainThreadMarker) {
    let used = Tokens {
        input: 888_000_000,
        output: 888_000,
        microdollars: 8_888_000_000,
        ..Tokens::default()
    };
    let view = View {
        tokens: Some((used, samples::NOW)),
        ..samples::ready()
    };
    let windows = Windows::new(Rc::new(|_| {}), Rc::new(|| {}), mtm);
    windows.show(Shown::Box.content(&view, &samples::own()), true);
    let menu = windows.menu_box.open(None, Mac::default().display);
    let page = menu.contentView().expect("a window has one");
    page.layoutSubtreeIfNeeded();
    for words in ["Tokens today", "888M in, 888k out, about $8888"] {
        let all = look::saying(&page, words).toolTip();
        assert!(all.is_none(), "{words} is cut");
    }
}

pub fn everything_one_can_use_has_a_name_to_be_spoken(mtm: MainThreadMarker) {
    let is_nameless = |_: &NSWindow, view: &NSView| {
        let is_control = view.downcast_ref::<NSControl>().is_some() && !view.isKindOfClass(NSScroller::class());
        is_control && view.accessibilityLabel().is_none_or(|name| name.is_empty())
    };
    let mut cases = ours();
    cases.push((Window::History, Shown::History, samples::used()));
    let nameless = wrong(cases, is_nameless, mtm);
    assert!(nameless.is_empty(), "{nameless:#?}");
}

pub fn a_window_is_as_high_as_its_page(mtm: MainThreadMarker) {
    let windows = Windows::new(Rc::new(|_| {}), Rc::new(|| {}), mtm);
    let window = &windows.frame(Window::Settings).window;
    let show = |own: &Own| {
        windows.show(Shown::Settings.content(&samples::used(), own), true);
        window.frame()
    };
    let mut own = samples::own();
    let usual = show(&own);
    own.login.trouble = Some("not allowed".into());
    let taller = show(&own);
    assert!(taller.size.height > usual.size.height);
    assert_eq!(taller.max().y, usual.max().y, "its upper edge stays there");

    own.login.trouble = None;
    show(&own);
    let screen = NSScreen::screens(mtm)
        .firstObject()
        .expect("a Mac with a screen")
        .visibleFrame();
    window.setFrameOrigin(NSPoint::new(100.0, screen.min().y + 5.0));
    own.login.trouble = Some("not allowed".into());
    assert_eq!(
        show(&own).min().y,
        screen.min().y,
        "it goes up when there is none below"
    );
}
