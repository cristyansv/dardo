//! The windows together: what opens, what closes, and what the app hears.

use std::sync::Arc;

use freefall_app::{Settings, Shortcut, View, Wish};
use freefall_ui::testing::host::*;
use freefall_ui::testing::{Pane, Shown, Step, samples};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSEventModifierFlags, NSEventType, NSPopUpButton,
    NSScrollView, NSSwitch, NSTextField, NSTextInputClient, NSTextView,
};
use objc2_foundation::{NSNotFound, NSPoint, NSRange, ns_string};
use tokio::sync::mpsc::error::TryRecvError;

use super::look;
use super::stage::{Mac, Stage, rect};

const ASK: &str = "Ask Freefall to do something";
const ESC: u16 = 53;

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
    let stage = Stage::new(samples::ready(), mtm);
    assert_eq!(stage.app.shown(), []);
    stage.hot_key(Key::Open);
    assert_eq!(stage.app.shown(), [Shown::Box]);
    let frame = stage.window().frame();
    assert_eq!((frame.mid().x, frame.max().y, frame.size.width), (960.0, 1043.0, 360.0));
    let field = stage.named::<NSTextField>(ASK);
    assert!(field.currentEditor().is_some(), "one can write at once");
    stage.hot_key(Key::Open);
    assert_eq!(stage.app.shown(), []);
}

pub fn the_box_grows_then_scrolls_and_shrinks_back(mtm: MainThreadMarker) {
    let low = Mac {
        display: Display {
            frame: rect(0.0, 0.0, 1280.0, 540.0),
            visible: rect(0.0, 0.0, 1280.0, 515.0),
            notch: None,
        },
        ..Mac::default()
    };
    let stage = Stage::on(low, samples::new(), mtm);
    stage.hot_key(Key::Open);
    let window = stage.window();
    let small = window.frame();
    let long = View {
        tasks: samples::working().tasks,
        ..samples::answered()
    };
    stage.app.hear(long);
    let tall = window.frame();
    assert!(small.size.height < tall.size.height);
    assert_eq!(tall.size.height, 467.0, "48 less than there is");
    assert_eq!(tall.max().y, small.max().y, "where one writes stays there");

    let scroll: Retained<NSScrollView> = window.contentView().expect("a page").downcast().expect("it scrolls");
    scroll.layoutSubtreeIfNeeded();
    let page = scroll.documentView().expect("a page");
    page.scrollPoint(NSPoint::new(0.0, page.frame().size.height));
    let end = scroll.documentVisibleRect().max().y;
    assert!(end >= page.frame().max().y - 1.0, "one gets to its end");

    stage.app.hear(samples::new());
    assert_eq!(window.frame(), small);
}

pub fn the_box_closes_with_esc_and_when_they_go_elsewhere(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::ready(), mtm);
    let esc = key(ESC, NSEventModifierFlags(0));
    stage.hot_key(Key::Open);
    assert!(!stage.app.key_down(&key(0, NSEventModifierFlags(0))), "they write an a");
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

pub fn esc_leaves_a_letter_that_is_half_written_to_the_keyboard(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::ready(), mtm);
    stage.hot_key(Key::Open);
    let editor = stage.named::<NSTextField>(ASK).currentEditor().expect("one can write");
    let editor: Retained<NSTextView> = editor.downcast().expect("the editor of the window");
    let here = NSRange::new(NSNotFound as usize, 0);
    // SAFETY: a string, where the selection is.
    unsafe { editor.setMarkedText_selectedRange_replacementRange(ns_string!("か"), NSRange::new(1, 0), here) };
    let esc = key(ESC, NSEventModifierFlags(0));
    assert!(!stage.app.key_down(&esc));
    editor.unmarkText();
    assert!(stage.app.key_down(&esc));
}

pub fn the_box_is_gone_before_the_answer_is_written_elsewhere(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::answered(), mtm);
    stage.hot_key(Key::Open);
    stage.press("Insert");
    assert_eq!(stage.app.shown(), []);
    assert!(stage.wishes().is_empty(), "we could still have the keyboard");
    let then = stage.mac.stepped_back.take().expect("another app comes to the front");
    then();
    assert!(matches!(stage.wishes()[..], [Wish::Insert]));
}

pub fn a_window_shows_what_is_new_only_while_it_is_open(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::ready(), mtm);
    stage.hot_key(Key::Open);
    stage.app.hear(samples::working());
    assert!(stage.has("Stop"));
    stage.hot_key(Key::Open);
    stage.app.hear(samples::ready());
    assert!(stage.has("Stop"), "nobody sees it");
    stage.hot_key(Key::Open);
    assert!(!stage.has("Stop"));
}

pub fn a_pane_finds_out_what_it_shows(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::used(), mtm);
    stage.hot_key(Key::Open);
    stage.press("Settings");
    assert_eq!(stage.app.shown(), [Shown::Pane(Pane::General)]);
    assert!(stage.wishes().is_empty());
    stage.turn_to(Pane::Models);
    assert_eq!(stage.app.shown(), [Shown::Pane(Pane::Models)]);
    assert!(matches!(stage.wishes()[..], [Wish::SeeModels]));
    stage.turn_to(Pane::Privacy);
    assert!(matches!(stage.wishes()[..], [Wish::SeePermissions]));
    let sees = stage.named::<NSPopUpButton>("What it sees");
    assert!(sees.itemTitles().iter().any(|title| title.to_string() == "Only Mail"));
}

pub fn what_takes_a_moment_comes_later(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::used(), mtm);
    stage.hot_key(Key::Open);
    stage.press("Settings");
    stage.wait(0.05);
    let opens = stage.named::<NSSwitch>("Open at login");
    assert_eq!(opens.state(), NSControlStateValueOn);
    stage.press("Open at login");
    stage.wait(0.05);
    assert_eq!(opens.state(), NSControlStateValueOff);
    stage.turn_to(Pane::Voice);
    let voices = || stage.named::<NSPopUpButton>("Voice").numberOfItems();
    assert_eq!(voices(), 1);
    stage.wait(0.05);
    assert_eq!(voices(), 3);
}

pub fn permissions_are_looked_at_for_as_long_as_they_show(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::used(), mtm);
    stage.app.came_to_the_front();
    assert!(stage.wishes().is_empty(), "nobody looks");
    stage.hot_key(Key::Open);
    stage.press("Settings");
    stage.turn_to(Pane::Privacy);
    stage.wishes();
    stage.app.came_to_the_front();
    assert!(matches!(stage.wishes()[..], [Wish::SeePermissions]));
    stage.wait(1.1);
    assert!(matches!(stage.wishes()[..], [Wish::SeePermissions]));
    stage.close();
    stage.wait(1.1);
    assert!(stage.wishes().is_empty());
}

pub fn the_first_steps_open_by_themselves_and_end(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::installed(), mtm);
    assert_eq!(stage.app.shown(), [Shown::Step(Step::Agent)]);
    assert!(matches!(stage.wishes()[..], [Wish::SeeModels]));
    stage.press("Continue");
    stage.press("I understand");
    assert_eq!(stage.app.shown(), [Shown::Step(Step::Permissions)]);
    stage.press("Continue");
    stage.press("Continue");
    stage.press("Done");
    assert_eq!(stage.app.shown(), []);
    let mut settings = Settings::default();
    for wish in stage.wishes() {
        if let Wish::Change(change) = wish {
            change(&mut settings);
        }
    }
    assert!(settings.welcomed && settings.model.is_some());

    // Freefall is opened again, before that and after it.
    stage.app.open_again();
    assert_eq!(stage.app.shown(), [Shown::Step(Step::Agent)]);
    stage.close();
    stage.app.hear(samples::ready());
    stage.app.open_again();
    assert_eq!(stage.app.shown(), [Shown::Box]);
    let opened = stage.mac.front.borrow().len();
    stage.app.open_again();
    assert_eq!(stage.mac.front.borrow().len(), opened, "it is there already");
}

pub fn whoever_is_new_is_asked_about_alone(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::ready(), mtm);
    let asks = View {
        asks: true,
        ..samples::ready()
    };
    stage.app.hear(asks);
    assert_eq!(stage.app.shown(), [Shown::Step(Step::Sharing)]);
    assert!(!stage.has("Back"));
    stage.press("Not now");
    assert!(matches!(stage.wishes()[..], [Wish::Agree(false)]));
    assert_eq!(stage.app.shown(), []);
}

pub fn the_next_keys_are_the_new_shortcut(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::ready(), mtm);
    let ours = stage.mac.ours.borrow().clone();
    assert_eq!(ours, [(Key::Talk, Shortcut::talk()), (Key::Open, Shortcut::open())]);
    stage.hot_key(Key::Open);
    stage.press("Settings");
    stage.turn_to(Pane::Shortcuts);
    stage.press("Change Hold to talk, now Control and Space");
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
    let another = |settings: &mut Settings| settings.stop = Some(Shortcut::talk_elsewhere());
    stage.app.hear(with(samples::ready(), another));
    assert_eq!(talks(stage.wishes()), [true, false]);
    stage.app.hear(samples::ready());
    assert!(talks(stage.wishes()).is_empty(), "once is enough");
}

pub fn the_talk_keys_are_others_where_those_change_the_keyboard(mtm: MainThreadMarker) {
    let mac = Mac {
        changes: vec![Shortcut::talk()],
        ..Mac::default()
    };
    let stage = Stage::on(mac, samples::ready(), mtm);
    assert_eq!(stage.mac.ours.borrow()[0], (Key::Talk, Shortcut::talk_elsewhere()));
}

pub fn the_app_hears_that_somebody_else_has_our_keys(mtm: MainThreadMarker) {
    let mac = Mac {
        taken: vec![Shortcut::talk()],
        ..Mac::default()
    };
    let mut stage = Stage::on(mac, samples::ready(), mtm);
    assert!(matches!(&stage.wishes()[..], [Wish::TalkKeys(Some(_))]));
    stage.app.hear(samples::working());
    assert!(stage.wishes().is_empty(), "it knows");
}

pub fn a_task_opens_from_the_box(mtm: MainThreadMarker) {
    let stage = Stage::new(samples::ready(), mtm);
    stage.hot_key(Key::Open);
    stage.press("Rename the holiday photos");
    assert_eq!(stage.app.shown(), [Shown::History]);
    assert_eq!(stage.window().title().to_string(), "History");
    let all = look::words(&stage.window().contentView().expect("a window has one"));
    assert!(
        all.iter().any(|words| words == "14 Dec 12:37 · Background · 12 s"),
        "{all:?}"
    );
}

pub fn nobody_wishes_for_anything_after_they_quit(mtm: MainThreadMarker) {
    let mut stage = Stage::new(samples::ready(), mtm);
    stage.hot_key(Key::Open);
    stage.press("Quit");
    assert!(stage.mac.has_quit.get());
    stage.app.end();
    assert!(matches!(stage.wishes.try_recv(), Err(TryRecvError::Disconnected)));
    stage.hot_key(Key::Stop);
}
