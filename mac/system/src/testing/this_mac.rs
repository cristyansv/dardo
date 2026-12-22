//! For the tests that act on the Mac they run on.

use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType};
use objc2_core_graphics::CGSessionCopyCurrentDictionary;

/// Runs them when the user asked for it. `what`: they do to the Mac.
pub fn on_this_mac(what: &str, tests: impl FnOnce()) {
    if std::env::var_os("FREEFALL_MAC").is_none() {
        println!("left out: {what} (FREEFALL_MAC=1 runs it)");
    } else if is_locked() {
        println!("left out: the screen is locked, and no app shows or says what is in its windows");
    } else {
        tests();
    }
}

fn is_locked() -> bool {
    let session = CGSessionCopyCurrentDictionary();
    // SAFETY: its keys are strings, and its values are some object.
    let session =
        session.map(|session| unsafe { CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(session) });
    let locked = session.and_then(|session| session.get(&CFString::from_static_str("CGSSessionScreenIsLocked")));
    locked.is_some_and(|locked| locked.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool))
}
