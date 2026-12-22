//! The window of the settings: a pane for each of its tabs.

use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSImage, NSTabView, NSTabViewController, NSTabViewControllerTabStyle, NSTabViewItem, NSViewController,
    NSWindowToolbarStyle,
};
use objc2_foundation::{NSSize, NSString};

use super::{Frame, Moved};
use crate::draw::{Act, Sheet};
use crate::page::Page;
use crate::pages::settings::Pane;
use crate::place::Display;

const WIDTH: f64 = 560.0;
/// Until there is a page in it.
const HEIGHT: f64 = 400.0;

define_class!(
    // SAFETY: it calls the original of the one method it changes.
    #[unsafe(super(NSTabViewController))]
    #[thread_kind = MainThreadOnly]
    #[ivars = OnceCell<Moved>]
    struct Tabs;

    impl Tabs {
        #[unsafe(method(tabView:didSelectTabViewItem:))]
        fn turned(&self, tabs: &NSTabView, item: Option<&NSTabViewItem>) {
            // SAFETY: with what it was called with.
            let () = unsafe { msg_send![super(self), tabView: tabs, didSelectTabViewItem: item] };
            if let Some(moved) = self.ivars().get() {
                moved();
            }
        }
    }
);

pub struct Settings {
    pub frame: Frame,
    tabs: Retained<Tabs>,
    /// One for each pane, in the order of `Pane::ALL`.
    sheets: Vec<Sheet>,
}

impl Settings {
    pub fn new(act: &Act, moved: Moved, mtm: MainThreadMarker) -> Settings {
        let tabs = Tabs::alloc(mtm).set_ivars(OnceCell::new());
        // SAFETY: `init` of an NSTabViewController.
        let tabs: Retained<Tabs> = unsafe { msg_send![super(tabs), init] };
        tabs.setTabStyle(NSTabViewControllerTabStyle::Toolbar);
        let sheet = |pane: Pane| {
            let sheet = Sheet::new(WIDTH, act.clone(), mtm);
            let holder = NSViewController::new(mtm);
            holder.setView(sheet.view());
            let tab = NSTabViewItem::tabViewItemWithViewController(&holder);
            tab.setLabel(&NSString::from_str(pane.name()));
            let symbol = NSString::from_str(pane.symbol());
            tab.setImage(NSImage::imageWithSystemSymbolName_accessibilityDescription(&symbol, None).as_deref());
            tabs.addTabViewItem(&tab);
            sheet
        };
        let sheets = Pane::ALL.map(sheet).into();
        let size = NSSize::new(WIDTH, HEIGHT);
        let frame = Frame::new("Settings", size, moved.clone(), mtm);
        frame.window.setToolbarStyle(NSWindowToolbarStyle::Preference);
        frame.window.setContentViewController(Some(&tabs));
        // The tabs come with a size of their own.
        frame.window.setContentSize(size);
        frame.window.center();
        // They were turned to the first one while they were made.
        let _ = tabs.ivars().set(moved);
        Settings { frame, tabs, sheets }
    }

    fn place(&self) -> usize {
        self.tabs.selectedTabViewItemIndex().try_into().unwrap_or_default()
    }

    pub fn pane(&self) -> Pane {
        Pane::ALL[self.place()]
    }

    pub fn turn_to(&self, pane: Pane) {
        let place = Pane::ALL.iter().position(|one| *one == pane).unwrap_or_default();
        self.tabs.setSelectedTabViewItemIndex(place as isize);
    }

    /// The pane they look at.
    pub fn show(&self, page: Page, is_news: bool) {
        let sheet = &self.sheets[self.place()];
        sheet.show(page, is_news);
        self.fit(sheet.height());
    }

    /// As high as its page. Its upper edge stays there if it can.
    fn fit(&self, height: f64) {
        let window = &self.frame.window;
        let more = height - window.contentLayoutRect().size.height;
        if more == 0.0 {
            return;
        }
        let mut frame = window.frame();
        frame.size.height += more;
        frame.origin.y -= more;
        let frame = window
            .screen()
            .map_or(frame, |screen| Display::of(&screen).inside(frame));
        window.setFrame_display(frame, true);
    }
}
