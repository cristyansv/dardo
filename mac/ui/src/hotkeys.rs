//! Shortcuts that work in every app. Carbon is old, and has them without the
//! permission to see all that the user types.

use std::ffi::{c_ulong, c_void};
use std::ptr;

use freefall_app::Shortcut;
use objc2::MainThreadMarker;

use crate::host::Told;
use crate::shortcuts::{Key, for_carbon};

/// They are ours for as long as this lives.
pub struct HotKeys {
    keys: Vec<*mut c_void>,
    handler: *mut c_void,
    /// The handler has its address.
    _told: Box<Told>,
}

impl HotKeys {
    /// And those that macOS does not give us: another app has them.
    pub fn new(keys: &[(Key, Shortcut)], told: Told, _: MainThreadMarker) -> (HotKeys, Vec<Shortcut>) {
        let told = Box::new(told);
        let mut handler = ptr::null_mut();
        let kinds = [PRESSED, RELEASED].map(|kind| EventTypeSpec { class: KEYBOARD, kind });
        // SAFETY: on the main thread. There are as many kinds as it says, and
        // the box stays where it is until the handler is gone.
        let target = unsafe {
            let target = GetApplicationEventTarget();
            let told = (&raw const *told).cast_mut().cast();
            InstallEventHandler(
                target,
                handle,
                kinds.len() as c_ulong,
                kinds.as_ptr(),
                told,
                &raw mut handler,
            );
            target
        };
        let mut ours = HotKeys {
            keys: vec![],
            handler,
            _told: told,
        };
        let mut taken = vec![];
        for (key, shortcut) in keys {
            let id = EventHotKeyId {
                signature: OURS,
                id: *key as u32,
            };
            let mut hot_key = ptr::null_mut();
            // SAFETY: on the main thread, with room for the one it makes.
            let status = unsafe {
                RegisterEventHotKey(
                    shortcut.code.into(),
                    for_carbon(shortcut),
                    id,
                    target,
                    0,
                    &raw mut hot_key,
                )
            };
            match status {
                NO_ERROR => ours.keys.push(hot_key),
                _ => taken.push(shortcut.clone()),
            }
        }
        (ours, taken)
    }
}

impl Drop for HotKeys {
    fn drop(&mut self) {
        // SAFETY: each is there once, and it stays on the main thread, where
        // it was made: a pointer goes to no other.
        unsafe {
            for hot_key in &self.keys {
                UnregisterEventHotKey(*hot_key);
            }
            RemoveEventHandler(self.handler);
        }
    }
}

extern "C" fn handle(_: *mut c_void, event: *mut c_void, told: *mut c_void) -> i32 {
    let mut id = EventHotKeyId { signature: 0, id: 0 };
    // SAFETY: Carbon calls it on the main thread with an event that lives
    // meanwhile, and there is room for what is asked of it. The box is there
    // for as long as the handler is.
    let (is_pressed, told) = unsafe {
        let room = size_of::<EventHotKeyId>() as c_ulong;
        let out = (&raw mut id).cast();
        GetEventParameter(
            event,
            DIRECT_OBJECT,
            HOT_KEY_ID,
            ptr::null_mut(),
            room,
            ptr::null_mut(),
            out,
        );
        (GetEventKind(event) == PRESSED, Told::clone(&*told.cast()))
    };
    match Key::ALL
        .into_iter()
        .find(|key| *key as u32 == id.id && id.signature == OURS)
    {
        Some(key) => {
            told(key, is_pressed);
            NO_ERROR
        }
        None => NOT_HANDLED,
    }
}

const fn code(letters: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*letters)
}

/// Freefall's.
const OURS: u32 = code(b"FFLL");
const KEYBOARD: u32 = code(b"keyb");
const PRESSED: u32 = 5;
const RELEASED: u32 = 6;
const DIRECT_OBJECT: u32 = code(b"----");
const HOT_KEY_ID: u32 = code(b"hkid");
const NO_ERROR: i32 = 0;
const NOT_HANDLED: i32 = -9874;

#[repr(C)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[repr(C)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: Handler,
        count: c_ulong,
        kinds: *const EventTypeSpec,
        data: *mut c_void,
        made: *mut *mut c_void,
    ) -> i32;
    fn RemoveEventHandler(handler: *mut c_void) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: *mut c_void,
        options: u32,
        made: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(hot_key: *mut c_void) -> i32;
    fn GetEventKind(event: *mut c_void) -> u32;
    fn GetEventParameter(
        event: *mut c_void,
        name: u32,
        kind: u32,
        actual_kind: *mut u32,
        room: c_ulong,
        size: *mut c_ulong,
        data: *mut c_void,
    ) -> i32;
}
