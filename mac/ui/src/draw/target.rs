//! Whom a control on the screen tells what the user did with it.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSControl, NSControlStateValueOn, NSControlTextEditingDelegate, NSPopUpButton, NSTextFieldDelegate,
    NSTextView,
};
use objc2_foundation::{NSNotification, NSObjectProtocol};

use super::stepper::Stepper;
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
            if let (Kind::Seconds { set, .. }, Some(stepper)) = (&kind, sender.downcast_ref::<Stepper>()) {
                return self.run(set.clone(), stepper.seconds());
            }
            let Some(button) = sender.downcast_ref::<NSButton>() else { return };
            let menu = button.downcast_ref::<NSPopUpButton>();
            match kind {
                Kind::Switch { turn, .. } => self.run(turn, button.state() == NSControlStateValueOn),
                Kind::Choice { choose, .. } => {
                    // None is no place in any list.
                    let place = menu.and_then(|menu| menu.indexOfSelectedItem().try_into().ok());
                    self.run(choose, place.unwrap_or(usize::MAX));
                }
                // Its delegate hears of a field, and nobody touches the rest.
                Kind::Button { .. } | Kind::Seconds { .. } | Kind::Field { .. } | Kind::Time(_) | Kind::Dart => {}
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

    /// A copy: what it does may change this very control.
    fn kind(&self) -> Kind {
        self.ivars().kind.borrow().clone()
    }

    fn run<T: 'static>(&self, what: Do<T>, given: T) {
        (self.ivars().act)(Box::new(move |own| what.run(given, own)));
    }
}
