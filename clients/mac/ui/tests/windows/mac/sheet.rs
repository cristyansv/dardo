//! One page on the screen.

use std::cell::RefCell;
use std::rc::Rc;

use freefall_ui::testing::page::*;
use freefall_ui::testing::{OffScreen, Own, Sheet};
use objc2::rc::Retained;
use objc2::{DowncastTarget, MainThreadMarker};
use objc2_app_kit::{
    NSButton, NSControl, NSControlStateValueOff, NSControlStateValueOn, NSPopUpButton, NSScrollView,
    NSSegmentedControl, NSSwitch, NSTextField, NSTextInputClient, NSTextView, NSView,
};
use objc2_foundation::{NSPoint, NSRange, NSSize, ns_string};

use super::look;

/// A sheet in a window, and what its controls changed.
struct Shown {
    sheet: Sheet,
    window: OffScreen,
    own: Rc<RefCell<Own>>,
}

impl Shown {
    fn new(page: Page, mtm: MainThreadMarker) -> Shown {
        let own = Rc::new(RefCell::new(Own::default()));
        let act = {
            let own = own.clone();
            Rc::new(move |what: Box<dyn FnOnce(&mut Own)>| what(&mut own.borrow_mut()))
        };
        let sheet = Sheet::new(360.0, act, mtm);
        sheet.show(page, true);
        let window = OffScreen::new(sheet.view(), NSSize::new(360.0, sheet.height()), mtm);
        sheet.view().layoutSubtreeIfNeeded();
        Shown { sheet, window, own }
    }

    fn named<T: DowncastTarget>(&self, name: &str) -> Retained<T> {
        look::named(self.sheet.view(), name)
    }
}

fn ask(text: &str) -> Row {
    bare(field(text, "Ask", |text, own| own.ask = text, |own| own.ask.push('!')).named("Ask"))
}

pub fn a_field_keeps_its_text_its_selection_and_the_keyboard(mtm: MainThreadMarker) {
    let shown = Shown::new(Page::from([line("Ready"), ask("")]), mtm);
    let field = shown.named::<NSTextField>("Ask");
    assert!(shown.window.window.makeFirstResponder(Some(&field)));
    let editor = field.currentEditor().expect("it has the keyboard");
    editor.setString(ns_string!("open the mail"));
    editor.setSelectedRange(NSRange::new(5, 3));

    // Something comes above it, and something goes.
    let page = Page::from([
        line("Working"),
        sentence("Freefall cannot see the screen."),
        line("Live").with(switch(false, |_, _| {})),
        ask("open the mail"),
    ]);
    shown.sheet.show(page, true);
    shown
        .sheet
        .show(Page::from([line("Ready"), ask("open the mail")]), true);

    let now = shown.named::<NSTextField>("Ask");
    assert_eq!(now, field, "it is the same field");
    let editor = now.currentEditor().expect("it still has the keyboard");
    assert_eq!(editor.string().to_string(), "open the mail");
    assert_eq!(editor.selectedRange(), NSRange::new(5, 3));
}

pub fn a_cleared_field_is_empty(mtm: MainThreadMarker) {
    let shown = Shown::new(Page::from([ask("open the mail")]), mtm);
    let field = shown.named::<NSTextField>("Ask");
    shown.window.window.makeFirstResponder(Some(&field));
    shown.sheet.show(Page::from([ask("")]), false);
    assert_eq!(field.stringValue().to_string(), "");
    assert!(field.currentEditor().is_some(), "and one can go on writing");
}

pub fn what_the_user_does_reaches_the_page(mtm: MainThreadMarker) {
    let speeds = vec![(1, "Slow".into()), (2, "Fast".into())];
    let page = Page::from([
        ask(""),
        line("Mode").with(segments(speeds.clone(), &1, |speed, own| own.ask += &speed.to_string())),
        line("Voice").with(choice(speeds, &1, |speed, own| own.ask += &speed.to_string())),
        line("Live").with(switch(false, |on, own| own.ask += &on.to_string())),
        line("Send").with(button("Now", |own| own.ask += "now")),
        entry("An old task").opens(|own| own.ask += "old"),
    ]);
    let shown = Shown::new(page, mtm);
    let did = || std::mem::take(&mut shown.own.borrow_mut().ask);
    // SAFETY: nobody else is told.
    let click = |view: &NSControl| unsafe { view.performClick(None) };

    click(&shown.named::<NSButton>("Now"));
    assert_eq!(did(), "now");
    click(&shown.named::<NSButton>("An old task"));
    assert_eq!(did(), "old");
    click(&shown.named::<NSSwitch>("Live"));
    assert_eq!(did(), "true");
    let segments = shown.named::<NSSegmentedControl>("Mode");
    segments.setSelectedSegment(1);
    // SAFETY: as a click does it.
    unsafe { segments.sendAction_to(segments.action(), segments.target().as_deref()) };
    assert_eq!(did(), "2");
    let menu = shown.named::<NSPopUpButton>("Voice");
    menu.selectItemAtIndex(1);
    // SAFETY: as a click does it.
    unsafe { menu.sendAction_to(menu.action(), menu.target().as_deref()) };
    assert_eq!(did(), "2");

    let field = shown.named::<NSTextField>("Ask");
    shown.window.window.makeFirstResponder(Some(&field));
    let editor = field.currentEditor().expect("it has the keyboard");
    let editor: Retained<NSTextView> = editor.downcast().expect("the editor of the window");
    // SAFETY: a string, where the selection is.
    unsafe { editor.insertText_replacementRange(ns_string!("hello"), editor.selectedRange()) };
    assert_eq!(shown.own.borrow().ask, "hello");
    // SAFETY: what Return does.
    unsafe { editor.doCommandBySelector(objc2::sel!(insertNewline:)) };
    assert_eq!(did(), "hello!");
}

pub fn a_control_shows_what_the_user_did_until_there_is_news(mtm: MainThreadMarker) {
    let page = || Page::from([line("Live").with(switch(false, |_, _| {})), ask("")]);
    let shown = Shown::new(page(), mtm);
    let switch = shown.named::<NSSwitch>("Live");
    switch.setState(NSControlStateValueOn);
    shown.sheet.show(page(), false);
    assert_eq!(switch.state(), NSControlStateValueOn, "the app has not answered yet");
    shown.sheet.show(page(), true);
    assert_eq!(switch.state(), NSControlStateValueOff, "it stays off, says the app");
}

pub fn a_row_that_was_a_radio_button_is_no_link_afterwards(mtm: MainThreadMarker) {
    let page = |name: &str, mark: Mark| Page::from([line(name).marked(mark).opens(|_| {})]);
    let shown = Shown::new(page("Claude", Mark::Chosen(true)), mtm);
    let radio = shown.named::<NSButton>("Claude");
    shown.sheet.show(page("An old task", Mark::Done), true);
    assert_ne!(shown.named::<NSButton>("An old task"), radio);
}

pub fn two_options_may_have_the_same_name(mtm: MainThreadMarker) {
    let microphones = vec![
        (1, "USB Audio".to_owned()),
        (2, "USB Audio".to_owned()),
        (3, "Mac".to_owned()),
    ];
    let page = Page::from([line("Microphone").with(choice(microphones, &2, |_, _| {}))]);
    let shown = Shown::new(page, mtm);
    let menu = shown.named::<NSPopUpButton>("Microphone");
    assert_eq!((menu.numberOfItems(), menu.indexOfSelectedItem()), (3, 1));
}

/// Longer than the line there is for it.
const LINE: &str = "The invoice from Alonso is for 420 euros and is due on Friday, 8 January.\n";

pub fn an_answer_is_as_high_as_its_text(mtm: MainThreadMarker) {
    let shown = Shown::new(Page::from([bare(reading(LINE.trim()).named("Answer"))]), mtm);
    let answer = shown.named::<NSScrollView>("Answer");
    let text = answer.documentView().expect("the text").frame().size.height;
    assert_eq!((answer.frame().size.height, text), (32.0, 32.0), "two lines");
}

pub fn a_long_answer_begins_at_its_beginning_and_grows_where_one_reads(mtm: MainThreadMarker) {
    let long = LINE.repeat(8);
    let page = |text: &str| Page::from([bare(reading(text).named("Answer"))]);
    let shown = Shown::new(page(&long), mtm);
    let answer = shown.named::<NSScrollView>("Answer");
    let at = || answer.documentVisibleRect().origin.y;
    assert_eq!(answer.frame().size.height, 180.0, "it is no higher than that");
    assert_eq!(at(), 0.0);

    answer
        .documentView()
        .expect("the text")
        .scrollPoint(NSPoint::new(0.0, 50.0));
    shown.sheet.show(page(&format!("{long}And one more.")), true);
    shown.sheet.view().layoutSubtreeIfNeeded();
    assert_eq!(at(), 50.0, "they are reading there");

    shown.sheet.show(page(&format!("Another answer.\n{long}")), true);
    shown.sheet.view().layoutSubtreeIfNeeded();
    assert_eq!(at(), 0.0);
}

pub fn every_control_has_a_name_to_be_spoken(mtm: MainThreadMarker) {
    let page = Page::from([
        ask(""),
        line("Live").with(switch(false, |_, _| {})),
        bare(symbol("Settings", "gearshape", |_| {})),
        bare(hold("Talk", "mic", false, |_, _| {})),
        line("Notes").with(button("Remove", |_| {}).named("Remove the notes for Mail")),
        bare(reading("A long answer").named("The answer")),
    ]);
    let shown = Shown::new(page, mtm);
    for name in [
        "Ask",
        "Live",
        "Settings",
        "Talk",
        "Remove the notes for Mail",
        "The answer",
    ] {
        shown.named::<NSView>(name);
    }
}
