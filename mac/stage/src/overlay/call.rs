//! For AppKit, which calls back an object of its own kind.

use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{NSDictionary, NSString};

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Box<dyn Fn()>]
    pub(super) struct Call;

    impl Call {
        #[unsafe(method(call:))]
        fn call(&self, _from: Option<&AnyObject>) {
            (self.ivars())();
        }

        /// Something that it observes has another value.
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(
            &self,
            _what: Option<&NSString>,
            _of: Option<&AnyObject>,
            _change: Option<&NSDictionary>,
            _context: *mut c_void,
        ) {
            (self.ivars())();
        }
    }
);

impl Call {
    pub fn new(main: MainThreadMarker, does: impl Fn() + 'static) -> Retained<Call> {
        let call = Call::alloc(main).set_ivars(Box::new(does));
        // SAFETY: an object is made without anything.
        unsafe { msg_send![super(call), init] }
    }

    /// The method to ask of it.
    pub fn method() -> Sel {
        sel!(call:)
    }
}
