//! The lid of a MacBook.

use std::ffi::{CStr, c_char};
use std::ptr::{self, NonNull};

use objc2_core_foundation::{CFAllocator, CFBoolean, CFMutableDictionary, CFRetained, CFString, CFType};

/// What watches over the power of a Mac.
const POWER: &CStr = c"IOPMrootDomain";
/// Only a Mac with a lid has it.
const CLOSED: &str = "AppleClamshellState";

pub fn is_closed() -> bool {
    // SAFETY: the name is one, and IOKit takes what it makes of it.
    let power = unsafe { IOServiceGetMatchingService(0, IOServiceMatching(POWER.as_ptr())) };
    let key = CFString::from_static_str(CLOSED);
    // SAFETY: of a service that is not there it says nothing.
    let state = unsafe { IORegistryEntryCreateCFProperty(power, &key, ptr::null(), 0) };
    // SAFETY: it is ours, and nothing uses it after this.
    unsafe { IOObjectRelease(power) };
    // SAFETY: it is documented that the caller releases it.
    let state = NonNull::new(state).map(|state| unsafe { CFRetained::from_raw(state) });
    state
        .and_then(|state| state.downcast::<CFBoolean>().ok())
        .is_some_and(|state| state.as_bool())
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut CFMutableDictionary;
    fn IOServiceGetMatchingService(port: u32, matching: *mut CFMutableDictionary) -> u32;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: &CFString,
        allocator: *const CFAllocator,
        options: u32,
    ) -> *mut CFType;
    fn IOObjectRelease(object: u32) -> i32;
}
