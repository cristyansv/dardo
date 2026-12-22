//! One of many, in a menu: AppKit's own, with a face of ours.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSEvent, NSMenuItem, NSPopUpButton, NSView};
use objc2_foundation::{NSEdgeInsets, NSRect, NSSize, NSString};

use super::button::watch;
use super::faces::{Face, On, State};
use super::look::Theme;
use super::target::Target;
use super::words::Setting;
use crate::page::Style;

/// It is as wide as its words, up to here.
const WIDEST: f64 = 260.0;

define_class!(
    // SAFETY: a menu that draws itself. It calls the original of the one other
    // method it changes.
    #[unsafe(super(NSPopUpButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<bool>]
    pub struct Menu;

    impl Menu {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let state = State {
                is_on: false,
                is_near: self.ivars().get(),
                is_down: self.isHighlighted(),
                is_enabled: self.isEnabled(),
                theme: Theme::of(self),
            };
            let (words, note) = (self.words(), String::new());
            Face::Choice.draw(self.bounds(), &On { words, note }, state);
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn draws_no_layer(&self) -> bool {
            false
        }

        #[unsafe(method(intrinsicContentSize))]
        fn size(&self) -> NSSize {
            let NSSize { width, height } = Face::Choice.size(&self.words());
            NSSize::new(width.min(WIDEST), height)
        }

        /// It has no border that would lie around it.
        #[unsafe(method(alignmentRectInsets))]
        fn insets(&self) -> NSEdgeInsets {
            NSEdgeInsets { top: 0.0, left: 0.0, bottom: 0.0, right: 0.0 }
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn ring(&self) -> NSRect {
            self.bounds()
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_ring(&self) {
            Face::Choice.outline(self.bounds()).fill();
        }

        #[unsafe(method(mouseEntered:))]
        fn comes_near(&self, _: &NSEvent) {
            self.is_near(true);
        }

        #[unsafe(method(mouseExited:))]
        fn goes_away(&self, _: &NSEvent) {
            self.is_near(false);
        }

        #[unsafe(method(sendAction:to:))]
        fn send(&self, action: Option<Sel>, target: Option<&AnyObject>) -> bool {
            // It shows another one, which is as wide as it is.
            self.invalidateIntrinsicContentSize();
            // SAFETY: with what it was called with.
            unsafe { msg_send![super(self), sendAction: action, to: target] }
        }
    }
);

impl Menu {
    pub fn new(target: &Target, mtm: MainThreadMarker) -> Retained<Menu> {
        let menu = Menu::alloc(mtm).set_ivars(Cell::new(false));
        // SAFETY: `init` of an NSPopUpButton.
        let menu: Retained<Menu> = unsafe { msg_send![super(menu), init] };
        menu.setBordered(false);
        // Of what opens.
        menu.setFont(Some(&Setting::of(Style::Body).font()));
        // SAFETY: whoever has the menu has the target too.
        unsafe {
            menu.setTarget(Some(target));
            menu.setAction(Some(sel!(act:)));
        }
        watch(&menu);
        menu
    }

    /// `chosen`: `None` when it is none of them.
    pub fn show(&self, options: &[String], chosen: Option<usize>) {
        let shown: Vec<String> = self.itemTitles().iter().map(|title| title.to_string()).collect();
        if shown != options {
            self.fill(options);
        }
        self.selectItemAtIndex(chosen.map_or(-1, |place| place as isize));
        self.invalidateIntrinsicContentSize();
        NSView::setNeedsDisplay(self, true);
    }

    /// Two options may have the same name, which `addItemWithTitle` of the
    /// button would make one.
    fn fill(&self, options: &[String]) {
        self.removeAllItems();
        let Some(items) = self.menu() else { return };
        for option in options {
            let item = NSMenuItem::new(self.mtm());
            item.setTitle(&NSString::from_str(option));
            items.addItem(&item);
        }
    }

    fn words(&self) -> String {
        self.titleOfSelectedItem()
            .map_or_else(String::new, |title| title.to_string())
    }

    fn is_near(&self, is_near: bool) {
        self.ivars().set(is_near);
        NSView::setNeedsDisplay(self, true);
    }
}
