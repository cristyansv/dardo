//! Shortcuts that work in every app, as far as one gets without taking any:
//! Carbon hears that one went down, in this program only.

use std::cell::{OnceCell, RefCell};
use std::ffi::{c_ulong, c_void};
use std::ptr;
use std::rc::Rc;

use freefall_ui::testing::host::*;
use objc2::MainThreadMarker;

const PRESSED: u32 = 5;
const RELEASED: u32 = 6;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn CreateEvent(
        allocator: *const c_void,
        class: u32,
        kind: u32,
        when: f64,
        attributes: u32,
        made: *mut *mut c_void,
    ) -> i32;
    fn SetEventParameter(event: *mut c_void, name: u32, kind: u32, size: c_ulong, data: *const c_void) -> i32;
    fn SendEventToEventTarget(event: *mut c_void, target: *mut c_void) -> i32;
    fn ReleaseEvent(event: *mut c_void);
}

/// As macOS does with a key that a program has. Whether somebody took it.
fn send(kind: u32, whose: &[u8; 4], id: u32, _: MainThreadMarker) -> bool {
    let code = |letters: &[u8; 4]| u32::from_be_bytes(*letters);
    let id = [code(whose), id];
    let mut event = ptr::null_mut();
    // SAFETY: on the main thread. The event is there until it is released, and
    // the id is as large as it says.
    unsafe {
        let made = CreateEvent(ptr::null(), code(b"keyb"), kind, 0.0, 0, &raw mut event);
        assert_eq!(made, 0);
        let size = size_of_val(&id) as c_ulong;
        let set = SetEventParameter(event, code(b"----"), code(b"hkid"), size, (&raw const id).cast());
        assert_eq!(set, 0);
        let taken = SendEventToEventTarget(event, GetApplicationEventTarget()) == 0;
        ReleaseEvent(event);
        taken
    }
}

pub fn a_key_of_ours_is_told_when_it_goes_down_and_up(mtm: MainThreadMarker) {
    let heard = Rc::new(RefCell::new(vec![]));
    let note = {
        let heard = heard.clone();
        move |key, is_down| heard.borrow_mut().push((key, is_down))
    };
    let mac = ThisMac::new(mtm);
    assert!(mac.grab(&[], Rc::new(note)).is_empty());
    let (talk, open) = (Key::Talk as u32, Key::Open as u32);
    assert!(send(PRESSED, b"FFLL", talk, mtm));
    assert!(send(RELEASED, b"FFLL", talk, mtm));
    assert!(send(PRESSED, b"FFLL", open, mtm));
    assert!(!send(PRESSED, b"else", talk, mtm), "it is not ours");
    assert_eq!(
        *heard.borrow(),
        [(Key::Talk, true), (Key::Talk, false), (Key::Open, true)]
    );
    drop(mac);
    assert!(!send(PRESSED, b"FFLL", talk, mtm), "nobody wants to know any more");
}

/// The box that opens may find out that they have to be others.
pub fn a_key_may_change_the_keys(mtm: MainThreadMarker) {
    let mac = Rc::new(OnceCell::new());
    let change = {
        let mac = mac.clone();
        move |_, _| {
            let mac: &ThisMac = mac.get().expect("it is there");
            mac.grab(&[], Rc::new(|_, _| panic!("an old one")));
            mac.grab(&[], Rc::new(|_, _| {}));
        }
    };
    let this = mac.get_or_init(|| ThisMac::new(mtm));
    this.grab(&[], Rc::new(change));
    assert!(send(PRESSED, b"FFLL", Key::Open as u32, mtm));
    assert!(send(RELEASED, b"FFLL", Key::Open as u32, mtm));
}
