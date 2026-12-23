//! The windows together: what opens, what closes, and what the app hears.

use std::sync::Arc;

use freefall_app::{Settings, Shortcut, View, Wish};
use freefall_ui::testing::host::*;
use freefall_ui::testing::{Shown, samples};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSEventModifierFlags,
    NSEventType, NSPopUpButton, NSTableView,
};
use objc2_foundation::{NSIndexSet, NSPoint, ns_string};
use tokio::sync::mpsc::error::TryRecvError;

use super::look;
use super::stage::{Mac, Stage};

/// With the version at its right end.
pub const SETTINGS: &str = "Settings, 1.2.3";
const ESC: u16 = 53;
const RETURN: u16 = 36;
const DOWN: u16 = 125;
const UP: u16 = 126;

fn with(view: View, change: impl FnOnce(&mut Settings)) -> View {
    let mut settings = Settings::clone(&view.settings);
    change(&mut settings);
    View {
        settings: Arc::new(settings),
        ..view
    }
}

fn key(code: u16, modifiers: NSEventModifierFlags) -> Retained<NSEvent> {
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown, NSPoint::ZERO, modifiers, 0.0, 0, None, ns_string!(""), ns_string!(""), false, code,
    );
    event.expect("an event")
}

pub fn the_shortcut_opens_the_box_under_the_menu_bar_and_closes_it(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::ready(), mtm);
    assert_eq!(stage.app.shown(), []);
    stage.hot_key(Key::Open);
    assert_eq!(stage.app.shown(), [Shown::Box]);
    let told = stage.wishes();
    assert!(
        matches!(told[..], [Wish::Menu(true), Wish::SeeVersion]),
        "the app hears of it"
    );
    let frame = stage.window().frame();
    assert_eq!((frame.mid().x, frame.max().y, frame.size.width), (960.0, 1047.0, 300.0));
    stage.hot_key(Key::Open);
    assert_eq!(stage.app.shown(), []);
    assert!(matches!(stage.wishes()[..], [Wish::Menu(false)]));
}

pub fn the_box_grows_downwards_for_what_is_wrong(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::ready(), mtm);
    stage.hot_key(Key::Open);
    let small = stage.window().frame();
    stage.app.hear(samples::broken());
    let tall = stage.window().frame();
    assert!(small.size.height < tall.size.height);
    assert_eq!((tall.min().x, tall.max().y), (small.min().x, small.max().y));
    stage.app.hear(samples::ready());
    assert_eq!(stage.window().frame(), small);
}

pub fn the_arrows_and_return_do_what_they_do_in_a_menu(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::ready(), mtm);
    let press = |stage: &Stage, code: u16| stage.app.key_down(&key(code, NSEventModifierFlags(0)));
    assert!(!press(&stage, DOWN), "it is for somebody else");
    stage.hot_key(Key::Open);
    let lit = |stage: &Stage| {
        let lit = stage
            .window()
            .firstResponder()
            .and_then(|lit| lit.downcast::<NSButton>().ok());
        lit.and_then(|lit| lit.accessibilityLabel())
            .map(|name| name.to_string())
    };
    assert_eq!(lit(&stage), None);
    assert!(!press(&stage, RETURN), "there is nothing to press");
    for (code, name) in [
        (UP, "Quit"),
        (DOWN, "Quit"),
        (UP, SETTINGS),
        (UP, "Background"),
        (UP, "Live"),
        (UP, "Live"),
    ] {
        assert!(press(&stage, code));
        assert_eq!(lit(&stage).as_deref(), Some(name));
    }
    assert!(press(&stage, RETURN));
    assert!(matches!(
        stage.wishes()[..],
        [Wish::Menu(true), Wish::SeeVersion, Wish::Live(false)]
    ));
    assert_eq!(stage.app.shown(), [Shown::Box], "one sees that it is off");
    stage.hot_key(Key::Open);
    stage.hot_key(Key::Open);
    assert_eq!(lit(&stage), None, "it begins again");
}

pub fn the_box_closes_with_esc_and_when_they_go_elsewhere(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::ready(), mtm);
    let esc = key(ESC, NSEventModifierFlags(0));
    stage.hot_key(Key::Open);
    assert!(
        !stage.app.key_down(&key(0, NSEventModifierFlags(0))),
        "an a means nothing"
    );
    assert!(stage.app.key_down(&esc));
    assert_eq!(stage.app.shown(), []);
    assert!(!stage.app.key_down(&esc), "it is for somebody else now");

    stage.hot_key(Key::Open);
    let window = stage.window();
    // What AppKit does when another window gets the keyboard.
    window.resignKeyWindow();
    assert_eq!(stage.app.shown(), []);
}

pub fn the_click_that_closes_the_box_does_not_open_it_again(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::ready(), mtm);
    stage.app.clicked();
    assert_eq!(stage.app.shown(), [Shown::Box]);
    // The mouse goes down on the icon, and AppKit closes the box.
    stage.window().resignKeyWindow();
    // It goes up again.
    stage.app.clicked();
    assert_eq!(stage.app.shown(), []);
}

pub fn the_menus_have_the_keys_that_one_expects_in_a_field(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::ready(), mtm);
    let menus = stage.app.menu().itemArray();
    let items = menus
        .iter()
        .flat_map(|menu| menu.submenu().expect("a menu").itemArray());
    let keys: Vec<String> = items.map(|item| item.keyEquivalent().to_string()).collect();
    assert_eq!(keys, [",", "q", "z", "Z", "x", "c", "v", "a", "w"]);
}

pub fn a_window_shows_what_is_new_only_while_it_is_open(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::ready(), mtm);
    stage.hot_key(Key::Open);
    stage.app.hear(samples::broken());
    assert!(stage.has("Try again"));
    stage.hot_key(Key::Open);
    stage.app.hear(samples::ready());
    assert!(stage.has("Try again"), "nobody sees it");
    stage.hot_key(Key::Open);
    assert!(!stage.has("Try again"));
}

pub fn the_settings_find_out_what_they_show(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::used(), mtm);
    stage.hot_key(Key::Open);
    stage.press(SETTINGS);
    assert_eq!(stage.app.shown(), [Shown::Settings]);
    assert!(matches!(
        stage.wishes()[..],
        [Wish::Menu(true), Wish::SeeVersion, Wish::Menu(false), Wish::SeeVersion]
    ));
    let microphone = stage.named::<NSPopUpButton>("Microphone");
    let names = microphone.itemTitles();
    assert!(names.iter().any(|name| name.to_string() == "Studio Display Microphone"));
    stage.press("GitHub");
    assert_eq!(*stage.mac.pages.borrow(), ["https://github.com/manurueda/dardo"]);
}

pub fn what_takes_a_moment_comes_later(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::used(), mtm);
    stage.hot_key(Key::Open);
    stage.press(SETTINGS);
    let opens = stage.named::<NSButton>("Open at login");
    assert_eq!(opens.state(), NSControlStateValueOff);
    stage.wait(0.05);
    assert_eq!(opens.state(), NSControlStateValueOn);
    stage.press("Open at login");
    stage.wait(0.05);
    assert_eq!(opens.state(), NSControlStateValueOff);
}

pub fn permissions_are_looked_at_for_as_long_as_they_show(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::ready(), mtm);
    stage.wishes();
    stage.app.came_to_the_front();
    assert!(stage.wishes().is_empty(), "nobody looks");
    stage.app.hear(samples::installed());
    assert_eq!(stage.app.shown(), [Shown::FirstSteps]);
    stage.wishes();
    stage.app.came_to_the_front();
    assert!(matches!(stage.wishes()[..], [Wish::SeePermissions]));
    stage.wait(1.1);
    assert!(matches!(stage.wishes()[..], [Wish::SeePermissions]));
    stage.close();
    stage.wait(1.1);
    assert!(stage.wishes().is_empty());
}

pub fn the_first_steps_open_by_themselves_and_go(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::installed(), mtm);
    assert_eq!(stage.app.shown(), [Shown::FirstSteps]);
    stage.wishes();
    stage.press("Allow");
    assert!(matches!(stage.wishes()[..], [Wish::Agree(true), Wish::Allow]));
    stage.app.hear(samples::allowing());
    assert!(!stage.has("Allow"), "macOS has the word");
    stage.app.hear(samples::refused());
    stage.press("Open System Settings");
    assert!(matches!(stage.wishes()[..], [Wish::OpenSystemSettings]));
    stage.app.hear(samples::stale());
    stage.press("Restart Dardo");
    assert!(stage.mac.comes_back.get() && stage.mac.has_quit.get());

    // Freefall is opened again, before all of it is there and after that.
    stage.close();
    assert_eq!(stage.app.shown(), []);
    stage.app.open_again();
    assert_eq!(stage.app.shown(), [Shown::FirstSteps]);
    stage.app.hear(samples::ready());
    assert_eq!(stage.app.shown(), [], "they are done");
    stage.app.open_again();
    assert_eq!(stage.app.shown(), [Shown::Box]);
    let opened = stage.mac.front.borrow().len();
    stage.app.open_again();
    assert_eq!(stage.mac.front.borrow().len(), opened, "it is there already");
}

pub fn the_first_row_of_the_menu_opens_them_again(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::blind(), mtm);
    stage.close();
    stage.hot_key(Key::Open);
    stage.window().layoutIfNeeded();
    let edges = |name: &str| {
        let row = stage.named::<NSButton>(name);
        let place = row.convertRect_toView(row.bounds(), None);
        (place.min().x, place.max().x)
    };
    assert_eq!(edges("Needs you"), edges(SETTINGS), "the dart lights up with its words");
    stage.press("Needs you");
    assert_eq!(stage.app.shown(), [Shown::FirstSteps]);
}

pub fn the_app_hears_that_there_is_no_icon(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::ready(), mtm);
    stage.wishes();
    let view = View {
        seeks_icon: true,
        ..samples::ready()
    };
    stage.app.hear(view);
    assert!(matches!(stage.wishes()[..], [Wish::Icon(None)]));
}

pub fn the_next_keys_are_the_new_shortcut(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::ready(), mtm);
    let ours = stage.mac.ours.borrow().clone();
    assert_eq!(ours, [(Key::Open, Shortcut::open())]);
    stage.hot_key(Key::Open);
    stage.press(SETTINGS);
    stage.choose("Mute and unmute", "Other keys…");
    assert_eq!(*stage.mac.ours.borrow(), [], "they can press the old ones too");

    let modifiers = NSEventModifierFlags::Option | NSEventModifierFlags::Command;
    assert!(stage.app.key_down(&key(40, modifiers)), "nobody else gets them");
    assert_eq!(*stage.mac.ours.borrow(), ours, "until the app has answered");
    let Some(Wish::Change(change)) = stage.wishes().pop() else {
        panic!("no other shortcut");
    };
    stage.app.hear(with(samples::ready(), change));
    let talk: Shortcut = "option+cmd+k".parse().expect("a shortcut");
    assert_eq!(stage.mac.ours.borrow()[0], (Key::Talk, talk));
}

/// macOS says nothing of a key that goes up when it is not ours any more.
pub fn it_does_not_go_on_listening_when_the_keys_they_hold_change(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::ready(), mtm);
    let talks = |wishes: Vec<Wish>| -> Vec<bool> {
        let talks = wishes.into_iter().filter_map(|wish| match wish {
            Wish::Talk(on) => Some(on),
            _ => None,
        });
        talks.collect()
    };
    stage.hot_key(Key::Talk);
    let another = |settings: &mut Settings| settings.stop = "option+cmd+k".parse().ok();
    stage.app.hear(with(samples::ready(), another));
    assert_eq!(talks(stage.wishes()), [true, false]);
    stage.app.hear(samples::ready());
    assert!(talks(stage.wishes()).is_empty(), "once is enough");
}

pub fn the_app_hears_that_macos_dictates_with_the_same_keys(mtm: MainThreadMarker) {
    let mac = Mac {
        dictates: true,
        ..Mac::default()
    };
    let mut stage = Stage::on(mac, samples::ready(), mtm);
    assert!(matches!(&stage.wishes()[..], [Wish::TalkKeys(Err(_))]));
}

pub fn the_app_hears_that_somebody_else_has_our_keys(mtm: MainThreadMarker) {
    let theirs = || "option+cmd+k".parse::<Shortcut>().expect("a shortcut");
    let talk = |settings: &mut Settings| settings.talk = Some(theirs());
    let mac = Mac {
        taken: vec![theirs()],
        ..Mac::default()
    };
    let mut stage = Stage::on(mac, with(samples::ready(), talk), mtm);
    assert!(matches!(&stage.wishes()[..], [Wish::TalkKeys(Err(_))]));
    stage.app.hear(with(samples::working(), talk));
    assert!(stage.wishes().is_empty(), "it knows");
}

pub fn what_is_sent_is_there_to_read_again(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::ready(), mtm);
    stage.hot_key(Key::Open);
    stage.press(SETTINGS);
    stage.press("Read what is sent");
    assert_eq!(stage.app.shown(), [Shown::Settings, Shown::FirstSteps]);
    assert!(!stage.has("Allow"), "they did that");
    stage.app.hear(samples::working());
    stage.close();
    assert_eq!(
        stage.app.shown(),
        [Shown::Settings],
        "it stays for as long as they read"
    );
}

pub fn the_history_opens_from_the_settings(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::ready(), mtm);
    stage.hot_key(Key::Open);
    stage.press(SETTINGS);
    stage.press("Open the history");
    assert!(stage.app.shown().contains(&Shown::History));
    assert_eq!(stage.window().title().to_string(), "History");
}

pub fn the_history_opens_where_the_chosen_one_is(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::busy(200), mtm);
    let open = || {
        stage.hot_key(Key::Open);
        stage.press(SETTINGS);
        stage.press("Open the history");
        look::first::<NSTableView>(&stage.window().contentView().expect("a window has one"))
    };
    let table = open();
    let is_seen = |row: isize| table.rowsInRect(table.visibleRect()).contains(row as usize);
    assert!(is_seen(1) && !is_seen(150));
    table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(150), false);
    assert_eq!(table.selectedRow(), 150);
    assert!(!is_seen(150), "they do not look there");
    stage.close();
    open();
    assert!(is_seen(150));
}

pub fn nobody_wishes_for_anything_after_they_quit(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::ready(), mtm);
    stage.hot_key(Key::Open);
    stage.press("Quit");
    assert!(stage.mac.has_quit.get());
    stage.wishes();
    stage.app.end();
    assert!(matches!(stage.wishes.try_recv(), Err(TryRecvError::Disconnected)));
    stage.hot_key(Key::Stop);
}
