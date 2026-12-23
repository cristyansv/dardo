//! One page on the screen.

use std::cell::RefCell;
use std::rc::Rc;

use freefall_app::TalkKey;
use freefall_ui::testing::page::*;
use freefall_ui::testing::{Act, Floor, Lie, OffScreen, Own, Sheet};
use objc2::rc::Retained;
use objc2::{DowncastTarget, MainThreadMarker};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControl, NSControlStateValueOff, NSControlStateValueOn, NSPopUpButton, NSTextField,
    NSTextInputClient, NSTextView, NSView,
};
use objc2_foundation::{NSRange, NSSize, NSString, ns_string};

use super::look;

const FLOOR: Floor = Floor {
    width: 360.0,
    top: 10.0,
    bottom: 10.0,
    edge: 10.0,
    pad: 10.0,
    lie: Lie::Plates,
};

/// A sheet in a window, and what its controls changed.
pub struct Shown {
    pub sheet: Sheet,
    pub window: OffScreen,
    pub own: Rc<RefCell<Own>>,
}

impl Shown {
    pub fn new(page: Page, mtm: MainThreadMarker) -> Shown {
        let own = Rc::new(RefCell::new(Own::default()));
        let act = {
            let own = own.clone();
            Rc::new(move |what: Box<dyn FnOnce(&mut Own)>| what(&mut own.borrow_mut()))
        };
        let act: Act = act;
        let sheet = Sheet::new(FLOOR, &act, mtm);
        sheet.show(page, true);
        let window = OffScreen::new(sheet.view(), NSSize::new(FLOOR.width, sheet.height()), mtm);
        sheet.view().layoutSubtreeIfNeeded();
        Shown { sheet, window, own }
    }

    pub fn named<T: DowncastTarget>(&self, name: &str) -> Retained<T> {
        look::named(self.sheet.view(), name)
    }
}

fn ask(text: &str) -> Row {
    bare(field(text, "Ask", |text, own| own.search = text, |own| own.search.push('!')).named("Ask"))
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
        sentence("It cannot see the screen."),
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

pub fn a_hint_is_as_high_as_what_is_written_in_its_place(mtm: MainThreadMarker) {
    let shown = Shown::new(Page::from([ask("")]), mtm);
    let field = shown.named::<NSTextField>("Ask");
    let height = || field.intrinsicContentSize().height;
    let hint = height();
    shown.sheet.show(Page::from([ask("Jump")]), true);
    // A line of its own letters: the middle of both is that of the field.
    assert!((hint - height()).abs() <= 1.0, "{hint} {}", height());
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
    let speeds = vec![(1, "Slow".to_owned()), (2, "Fast".to_owned())];
    let page = Page::from([
        ask(""),
        line("Voice").with(choice(speeds, &1, |speed, own| own.search += &speed.to_string())),
        line("Live").with(switch(false, |on, own| own.search += &on.to_string())),
        line("Send").with(button("Now", |own| own.search += "now")),
        entry("An old task").opens(|own| own.search += "old"),
    ]);
    let shown = Shown::new(page, mtm);
    let did = || std::mem::take(&mut shown.own.borrow_mut().search);
    // SAFETY: nobody else is told.
    let click = |view: &NSControl| unsafe { view.performClick(None) };

    click(&shown.named::<NSButton>("Now"));
    assert_eq!(did(), "now");
    click(&shown.named::<NSButton>("An old task"));
    assert_eq!(did(), "old");
    click(&shown.named::<NSButton>("Live"));
    assert_eq!(did(), "true");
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
    assert_eq!(shown.own.borrow().search, "hello");
    // SAFETY: what Return does.
    unsafe { editor.doCommandBySelector(objc2::sel!(insertNewline:)) };
    assert_eq!(did(), "hello!");
}

pub fn a_control_shows_what_the_user_did_until_there_is_news(mtm: MainThreadMarker) {
    let page = || Page::from([line("Live").with(switch(false, |_, _| {})), ask("")]);
    let shown = Shown::new(page(), mtm);
    let switch = shown.named::<NSButton>("Live");
    switch.setState(NSControlStateValueOn);
    shown.sheet.show(page(), false);
    assert_eq!(switch.state(), NSControlStateValueOn, "the app has not answered yet");
    shown.sheet.show(page(), true);
    assert_eq!(switch.state(), NSControlStateValueOff, "it stays off, says the app");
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

/// With what mutes it: a key twice, or others.
fn mutes() -> Row {
    let twice = Item {
        words: "Control twice".into(),
        keys: Some(ToPress {
            keys: TalkKey::ControlTwice.keys(),
            has_light: true,
        }),
    };
    line("Mute").with(choice(vec![(1, twice), (2, "Others".to_owned().into())], &1, |_, _| {}))
}

pub fn keys_to_press_are_seen_as_a_picture_and_heard_as_words(mtm: MainThreadMarker) {
    let shown = Shown::new(Page::from([mutes()]), mtm);
    let menu = shown.named::<NSPopUpButton>("Mute");
    let items = menu.itemArray();
    let items = items
        .iter()
        .map(|item| (item.title().to_string(), item.attributedTitle().is_some()));
    let expected = [("Control twice".to_owned(), true), ("Others".to_owned(), false)];
    assert_eq!(items.collect::<Vec<_>>(), expected);
    // VoiceOver stops at its cell.
    let value = menu.cell().and_then(|cell| cell.accessibilityValue());
    let value = value.and_then(|value| value.downcast::<NSString>().ok());
    assert_eq!(value.map(|value| value.to_string()).as_deref(), Some("Control twice"));
}

pub fn a_row_with_keys_is_as_high_as_the_others_and_touches_none(mtm: MainThreadMarker) {
    let voice = |name: &str| line(name).with(choice(vec![(1, "Slow".to_owned())], &1, |_, _| {}));
    let usual = Shown::new(Page::from([voice("Above"), voice("Mute"), voice("Below")]), mtm);
    let shown = Shown::new(Page::from([voice("Above"), mutes(), voice("Below")]), mtm);
    assert_eq!(shown.sheet.height(), usual.sheet.height());
    let [above, keys, below] = ["Above", "Mute", "Below"].map(|name| {
        let menu = shown.named::<NSPopUpButton>(name);
        menu.convertRect_toView(menu.bounds(), None)
    });
    let row = (above.mid().y - below.mid().y) / 2.0;
    assert_eq!(above.mid().y - keys.mid().y, row);
    // Its light goes over what a control has, and not as far as the lines.
    let high = keys.size.height;
    assert!(above.size.height < high && high < row, "{high} in {row}");
}

pub fn what_a_switch_is_for_stands_under_it_and_is_spoken_as_its_help(mtm: MainThreadMarker) {
    let page = |about: &str| Page::from([turns("Background", false, |_, _| {}).explained(about)]);
    let shown = Shown::new(page(""), mtm);
    let switch = shown.named::<NSButton>("Background");
    let help = || switch.accessibilityHelp().map(|help| help.to_string());
    let small = shown.sheet.height();
    assert_eq!(help(), None);
    shown.sheet.show(page("Go on typing.\nIt works behind you."), true);
    assert!(shown.sheet.height() > small, "it has room of its own");
    assert_eq!(help().as_deref(), Some("Go on typing. It works behind you."));
    shown.sheet.show(page(""), true);
    assert_eq!((shown.sheet.height(), help()), (small, None));
}

pub fn there_is_more_under_the_pointer_and_for_who_hears_it(mtm: MainThreadMarker) {
    let used = || label("Tokens today").noted("4k in");
    let more = "3k of them again.".to_owned();
    let shown = Shown::new(Page::from([line("Listening"), used().hinted(&more)]), mtm);
    let told = || {
        let mut tips = vec![];
        look::each(shown.sheet.view(), &mut |view| {
            tips.extend(view.toolTip().map(|tip| tip.to_string()));
        });
        let help = look::saying(shown.sheet.view(), "4k in").accessibilityHelp();
        (tips, help.map(|help| help.to_string()))
    };
    assert_eq!(told(), (vec![more.clone()], Some(more.clone())));
    shown.sheet.show(Page::from([line("Listening"), used()]), true);
    assert_eq!(told(), (vec![], None));
}

pub fn more_of_a_row_is_the_help_of_what_one_uses_in_it(mtm: MainThreadMarker) {
    let shown = Shown::new(Page::from([mutes().hinted("Twice again unmutes it.")]), mtm);
    let menu = shown.named::<NSPopUpButton>("Mute");
    let help = || menu.accessibilityHelp().map(|help| help.to_string());
    assert_eq!(help().as_deref(), Some("Twice again unmutes it."));
    shown.sheet.show(Page::from([mutes()]), true);
    assert_eq!(help(), None);
}

pub fn every_note_ends_at_the_edge(mtm: MainThreadMarker) {
    // The first is only there to be read, and all of the second is a button.
    let page = Page::from([
        label("Tokens today").noted("4k in"),
        line("Settings").noted("4k in").opens(|_| {}),
    ]);
    let shown = Shown::new(page, mtm);
    let read = look::saying(shown.sheet.view(), "4k in");
    let button = shown.named::<NSButton>("Settings, 4k in");
    let (read, button) = (look::ends(&read), look::ends(&button));
    assert!((read - button).abs() <= 0.5, "{read} {button}");
}

pub fn every_control_has_a_name_to_be_spoken(mtm: MainThreadMarker) {
    let page = Page::from([
        ask(""),
        line("Live").with(switch(false, |_, _| {})),
        turns("Background", false, |_, _| {}),
        line("Settings").opens(|_| {}),
        line("Notes").with(button("Remove", |_| {}).named("Remove the notes for Mail")),
    ]);
    let shown = Shown::new(page, mtm);
    for name in ["Ask", "Live", "Background", "Settings", "Remove the notes for Mail"] {
        shown.named::<NSView>(name);
    }
}
