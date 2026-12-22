//! Whom a control on the screen tells what the user did with it.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControl, NSControlStateValueOn, NSControlTextEditingDelegate, NSPopUpButton, NSSegmentedControl, NSSwitch,
    NSTextFieldDelegate, NSTextView,
};
use objc2_foundation::{NSNotification, NSObjectProtocol};

use crate::own::Own;
use crate::page::{Do, Kind};

/// Does something with what the windows know, and looks after what comes of it.
pub type Act = Rc<dyn Fn(Box<dyn FnOnce(&mut Own)>)>;

pub struct Ivars {
    kind: RefCell<Kind>,
    act: Act,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(act:))]
        fn act(&self, sender: &AnyObject) {
            let kind = self.kind();
            // A menu has this too, and is no control.
            if let Kind::Button { press, .. } = kind {
                return self.run(press, ());
            }
            let Some(control) = sender.downcast_ref::<NSControl>() else { return };
            match kind {
                Kind::Hold { is_held, hold, .. } => self.run(hold, !is_held),
                Kind::Switch { turn, .. } => {
                    let switch = control.downcast_ref::<NSSwitch>();
                    self.run(turn, switch.is_some_and(|switch| switch.state() == NSControlStateValueOn));
                }
                Kind::Choice { choose, .. } => self.run(choose, place(control)),
                Kind::Slider { slide, .. } => self.run(slide, control.doubleValue()),
                // Its delegate hears of a field, and nobody touches the rest.
                Kind::Button { .. }
                | Kind::Field { .. }
                | Kind::Progress(_)
                | Kind::Parts(_)
                | Kind::Painted(_)
                | Kind::Reading(_)
                | Kind::Drop => {}
            }
        }
    }

    unsafe impl NSControlTextEditingDelegate for Target {
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self, news: &NSNotification) {
            let field = news.object().and_then(|field| field.downcast::<NSControl>().ok());
            if let (Kind::Field { typed, .. }, Some(field)) = (self.kind(), field) {
                self.run(typed, field.stringValue().to_string());
            }
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn does_command(&self, _: &NSControl, _: &NSTextView, command: Sel) -> bool {
            let is_return = command == sel!(insertNewline:);
            if let (true, Kind::Field { entered, .. }) = (is_return, self.kind()) {
                self.run(entered, ());
            }
            is_return
        }
    }

    unsafe impl NSTextFieldDelegate for Target {}
);

/// Of the option that is chosen now.
fn place(control: &NSControl) -> usize {
    let menu = control.downcast_ref::<NSPopUpButton>();
    let segments = control.downcast_ref::<NSSegmentedControl>();
    let place = menu.map(|menu| menu.indexOfSelectedItem());
    let place = place.or_else(|| segments.map(|segments| segments.selectedSegment()));
    // None is no place in any list.
    place.and_then(|place| place.try_into().ok()).unwrap_or(usize::MAX)
}

impl Target {
    pub fn new(kind: Kind, act: Act, mtm: MainThreadMarker) -> Retained<Target> {
        let kind = RefCell::new(kind);
        let target = Target::alloc(mtm).set_ivars(Ivars { kind, act });
        // SAFETY: `init` of an NSObject.
        unsafe { msg_send![super(target), init] }
    }

    pub fn does(&self, kind: Kind) {
        *self.ivars().kind.borrow_mut() = kind;
    }

    pub fn held(&self, is_down: bool) {
        if let Kind::Hold { hold, .. } = self.kind() {
            self.run(hold, is_down);
        }
    }

    /// A copy: what it does may change this very control.
    fn kind(&self) -> Kind {
        self.ivars().kind.borrow().clone()
    }

    fn run<T: 'static>(&self, what: Do<T>, given: T) {
        (self.ivars().act)(Box::new(move |own| what.run(given, own)));
    }
}
