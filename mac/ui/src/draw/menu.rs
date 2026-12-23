//! One of many, in a menu: AppKit's own, with a face of ours.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSEvent, NSMenuItem, NSPopUpButton, NSView};
use objc2_foundation::{NSEdgeInsets, NSRect, NSSize, NSString};

use super::button::watch;
use super::faces::{Face, On, State};
use super::keys;
use super::look::Theme;
use super::target::Target;
use super::words::Setting;
use crate::page::{Item, Style};

/// It is as wide as its words, up to here.
const WIDEST: f64 = 260.0;

#[derive(Default)]
pub struct Ivars {
    options: RefCell<Vec<Item>>,
    is_near: Cell<bool>,
}

define_class!(
    // SAFETY: a menu that draws itself. It calls the original of the one other
    // method it changes.
    #[unsafe(super(NSPopUpButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Menu;

    impl Menu {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let state = State {
                is_on: false,
                is_near: self.ivars().is_near.get(),
                is_down: self.isHighlighted(),
                is_enabled: self.isEnabled(),
                theme: Theme::of(self),
            };
            self.face().draw(self.bounds(), &self.on(), state);
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn draws_no_layer(&self) -> bool {
            false
        }

        #[unsafe(method(intrinsicContentSize))]
        fn size(&self) -> NSSize {
            let on = self.on();
            let NSSize { width, height } = self.face().size(&on);
            NSSize::new(if on.keys.is_some() { width } else { width.min(WIDEST) }, height)
        }

        /// It has no border that would lie around it.
        #[unsafe(method(alignmentRectInsets))]
        fn insets(&self) -> NSEdgeInsets {
            let over = self.face().over();
            NSEdgeInsets { top: over, left: 0.0, bottom: over, right: 0.0 }
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn ring(&self) -> NSRect {
            self.bounds()
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_ring(&self) {
            self.face().outline(self.bounds()).fill();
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
        let menu = Menu::alloc(mtm).set_ivars(Ivars::default());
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
    pub fn show(&self, options: &[Item], chosen: Option<usize>) {
        if *self.ivars().options.borrow() != options {
            self.fill(options);
        }
        self.selectItemAtIndex(chosen.map_or(-1, |place| place as isize));
        self.invalidateIntrinsicContentSize();
        NSView::setNeedsDisplay(self, true);
    }

    /// Two options may have the same name, which `addItemWithTitle` of the
    /// button would make one.
    fn fill(&self, options: &[Item]) {
        self.removeAllItems();
        let Some(items) = self.menu() else { return };
        for Item { words, keys } in options {
            let item = NSMenuItem::new(self.mtm());
            if let Some(keys) = keys {
                item.setAttributedTitle(Some(&keys::picture(keys)));
            }
            // After the picture, which would take their place: they are what
            // one hears.
            item.setTitle(&NSString::from_str(words));
            items.addItem(&item);
        }
        options.clone_into(&mut self.ivars().options.borrow_mut());
    }

    fn face(&self) -> Face {
        let has_keys = self.ivars().options.borrow().iter().any(|option| option.keys.is_some());
        if has_keys { Face::Keys } else { Face::Choice }
    }

    /// What is chosen.
    fn on(&self) -> On {
        let options = self.ivars().options.borrow();
        // None is no place in any list.
        let place = self.indexOfSelectedItem().try_into().unwrap_or(usize::MAX);
        let Item { words, keys } = options.get(place).cloned().unwrap_or_default();
        On {
            words,
            keys,
            ..On::default()
        }
    }

    fn is_near(&self, is_near: bool) {
        self.ivars().is_near.set(is_near);
        NSView::setNeedsDisplay(self, true);
    }
}
