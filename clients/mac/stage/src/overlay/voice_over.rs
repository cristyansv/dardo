//! What is painted is only layers. This is what VoiceOver finds there, and
//! what it is told.

use std::rc::Rc;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification,
    NSAccessibilityButtonRole, NSAccessibilityElement, NSAccessibilityGroupRole,
    NSAccessibilityPostNotificationWithUserInfo, NSAccessibilityPriorityKey, NSAccessibilityPriorityLevel,
    NSAccessibilityRole, NSAccessibilityStaticTextRole, NSApplication, NSView,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};

use crate::announcer::Announcement;
use crate::geometry::turned_over;
use crate::paint::{Button, rect};

/// `false`: that does not count now.
pub(super) type Press = Rc<dyn Fn(Button) -> bool>;

define_class!(
    // SAFETY: an element may have subclasses, and this one is not dropped in
    // a way of its own.
    #[unsafe(super(NSAccessibilityElement))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Option<(Button, Press)>]
    struct Element;

    impl Element {
        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            self.ivars().as_ref().is_some_and(|(button, press)| press(*button))
        }
    }
);

impl Element {
    fn new(marker: MainThreadMarker, role: &NSAccessibilityRole, press: Option<(Button, Press)>) -> Retained<Element> {
        let element = Element::alloc(marker).set_ivars(press);
        // SAFETY: an element is made without anything.
        let element: Retained<Element> = unsafe { msg_send![super(element), init] };
        element.setAccessibilityElement(true);
        element.setAccessibilityRole(Some(role));
        element
    }

    fn say(&self, words: &str) {
        self.setAccessibilityLabel(Some(&NSString::from_str(words)));
    }

    fn place(&self, area: Rect, main: Rect) {
        self.setAccessibilityFrame(rect(turned_over(area, main)));
    }
}

/// The parts of a view, which paints them itself.
pub(super) fn tell_of<'a>(view: &NSView, parts: impl IntoIterator<Item = &'a AnyObject>) {
    let parts: Vec<&AnyObject> = parts.into_iter().collect();
    // SAFETY: they are elements.
    unsafe { view.setAccessibilityChildren(Some(&NSArray::from_slice(&parts))) };
}

/// The pill of the companion. It stays the same element while its buttons are
/// the same, so that VoiceOver stays on it when its words change.
pub(super) struct Pill {
    group: Retained<Element>,
    buttons: Vec<(Button, Retained<Element>)>,
    says: String,
    area: Rect,
}

impl Pill {
    pub fn new(marker: MainThreadMarker, buttons: impl Iterator<Item = Button>, press: &Press) -> Pill {
        // SAFETY: both are constants of AppKit.
        let (group, button) = unsafe { (NSAccessibilityGroupRole, NSAccessibilityButtonRole) };
        let group = Element::new(marker, group, None);
        let buttons = buttons.map(|which| {
            let element = Element::new(marker, button, Some((which, press.clone())));
            element.say(match which {
                Button::Stop => "Stop task",
                Button::No => "Cancel",
                Button::Yes => "Do it now",
            });
            group.accessibilityAddChildElement(&element);
            (which, element)
        });
        Pill {
            buttons: buttons.collect(),
            group,
            says: String::new(),
            area: Rect::default(),
        }
    }

    pub fn has(&self, buttons: impl Iterator<Item = Button>) -> bool {
        buttons.eq(self.buttons.iter().map(|(button, _)| *button))
    }

    /// `main`: the main display.
    pub fn tell(&mut self, says: String, area: Rect, buttons: impl Iterator<Item = (Button, Rect)>, main: Rect) {
        if self.says != says {
            self.group.say(&says);
            self.says = says;
        }
        if self.area != area {
            self.area = area;
            self.group.place(area, main);
            for ((_, place), (_, button)) in buttons.zip(&self.buttons) {
                button.place(place, main);
            }
        }
    }

    pub fn part(&self) -> &AnyObject {
        &self.group
    }
}

/// Words on the screen.
pub(super) fn words(marker: MainThreadMarker, says: &str, area: Rect, main: Rect) -> Retained<AnyObject> {
    // SAFETY: a constant of AppKit.
    let element = Element::new(marker, unsafe { NSAccessibilityStaticTextRole }, None);
    element.say(says);
    element.place(area, main);
    element.into_super().into_super().into()
}

pub(super) fn announce(marker: MainThreadMarker, announcement: &Announcement) {
    let priority = if announcement.is_urgent {
        NSAccessibilityPriorityLevel::High
    } else {
        NSAccessibilityPriorityLevel::Medium
    };
    let words = NSString::from_str(&announcement.words);
    let priority = NSNumber::new_isize(priority.0);
    // SAFETY: the app is an element, and what goes with it is what this
    // notification takes.
    unsafe {
        let info = NSDictionary::from_slices(
            &[NSAccessibilityAnnouncementKey, NSAccessibilityPriorityKey],
            &[words.as_ref() as &AnyObject, priority.as_ref()],
        );
        NSAccessibilityPostNotificationWithUserInfo(
            &NSApplication::sharedApplication(marker),
            NSAccessibilityAnnouncementRequestedNotification,
            Some(&info),
        );
    }
}
