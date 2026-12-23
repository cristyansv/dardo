//! Room in a line for what is no letter.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_foundation::CFRetained;
use objc2_core_text::{CTRunDelegate, CTRunDelegateCallbacks, kCTRunDelegateCurrentVersion};

/// The value of `kCTRunDelegateAttributeName`: the letter that has it is not
/// drawn, and is so wide.
pub(super) fn room(width: f64) -> CFRetained<CTRunDelegate> {
    let calls = CTRunDelegateCallbacks {
        version: kCTRunDelegateCurrentVersion as isize,
        dealloc: Some(forget),
        getAscent: None,
        getDescent: None,
        getWidth: Some(tell),
    };
    let width = Box::into_raw(Box::new(width));
    // SAFETY: the calls are read while this one lasts, and each of them gets
    // what is made here.
    let room = unsafe { CTRunDelegate::new(NonNull::from(&calls), width.cast()) };
    room.expect("no memory for a number")
}

unsafe extern "C-unwind" fn tell(width: NonNull<c_void>) -> f64 {
    // SAFETY: it is there until `forget` is called.
    unsafe { *width.cast::<f64>().as_ref() }
}

unsafe extern "C-unwind" fn forget(width: NonNull<c_void>) {
    // SAFETY: a box had it, and this is the last call.
    drop(unsafe { Box::from_raw(width.cast::<f64>().as_ptr()) });
}
