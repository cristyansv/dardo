//! Which key types a character on the user's keyboard. Key codes are places:
//! code 0 is "a" on one keyboard and "q" on another, and there cmd+a would be
//! cmd+q.

use std::collections::HashMap;
use std::ffi::{c_ulong, c_void};
use std::ptr::{self, NonNull};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};

use block2::RcBlock;
use freefall_lines::keys::Key;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_core_foundation::{CFData, CFRetained, CFString, CFType};
use objc2_foundation::{NSDistributedNotificationCenter, NSOperationQueue, ns_string};

use crate::keys::{code, flags_of};
use crate::shortcuts::Shortcuts;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stroke {
    pub code: u16,
    /// The modifiers the character needs (`CGEventFlags`).
    pub flags: u64,
}

/// For any thread, once the main one has read the keyboard.
#[derive(Clone, Default)]
pub struct Layout(Arc<RwLock<Keyboard>>);

#[derive(Default)]
struct Keyboard {
    strokes: HashMap<char, Stroke>,
    shortcuts: Shortcuts,
}

/// Reads the keyboard again when the user changes it.
pub struct Following {
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Layout {
    pub fn follow(main: MainThreadMarker) -> (Layout, Following) {
        let layout = Layout::default();
        layout.read(main);
        let again = layout.clone();
        let changed = RcBlock::new(move |_| {
            if let Some(main) = MainThreadMarker::new() {
                again.read(main);
            }
        });
        let name = ns_string!("com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged");
        // SAFETY: the block runs on the main queue, and holds only what any
        // thread may use.
        let observer = unsafe {
            NSDistributedNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                Some(&NSOperationQueue::mainQueue()),
                &changed,
            )
        };
        (layout, Following { observer })
    }

    #[cfg(test)]
    pub fn of(strokes: impl IntoIterator<Item = (char, Stroke)>, shortcuts: Shortcuts) -> Layout {
        let strokes = strokes.into_iter().collect();
        Layout(Arc::new(RwLock::new(Keyboard { strokes, shortcuts })))
    }

    fn read(&self, main: MainThreadMarker) {
        let mut strokes = carbon::table(carbon::Keyboard::Chosen, main);
        // A keyboard without Latin letters still has cmd+c.
        for (character, stroke) in carbon::table(carbon::Keyboard::Latin, main) {
            strokes.entry(character).or_insert(stroke);
        }
        let shortcuts = Shortcuts::read(main);
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = Keyboard { strokes, shortcuts };
    }

    /// `None`: no key of this keyboard types it.
    pub fn stroke(&self, key: Key) -> Option<Stroke> {
        let mut characters = key.chars();
        match (characters.next(), characters.next()) {
            (Some(character), None) => self.keyboard().strokes.get(&character).copied(),
            _ => code(key).map(|code| Stroke { code, flags: 0 }),
        }
    }

    /// The keys that menus have for these. `None`: the same ones.
    pub fn in_menus(&self, keys: &[Key]) -> Option<Vec<Key>> {
        self.keyboard().shortcuts.moved(keys)
    }

    fn keyboard(&self) -> RwLockReadGuard<'_, Keyboard> {
        self.0.read().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        let center = NSDistributedNotificationCenter::defaultCenter();
        // SAFETY: it is the observer that the center gave.
        unsafe { center.removeObserver(self.observer.as_ref()) };
    }
}

/// The modifiers that make other characters out of the same keys, as Carbon
/// numbers them.
const PLAIN: u32 = 0;
const SHIFT: u32 = 2;
const OPTION: u32 = 8;

/// `types`: the character that a key types with those modifiers. Keys of the
/// main block come first, so that the "=" of a keypad does not hide shift+0.
fn table(types: impl Fn(u16, u32) -> Option<char>) -> HashMap<char, Stroke> {
    let main: Vec<u16> = (0..=50).chain([93, 94]).collect();
    let keypad: Vec<u16> = (65..128).collect();
    let mut table = HashMap::new();
    for codes in [main, keypad] {
        for with in [PLAIN, SHIFT, OPTION, SHIFT | OPTION] {
            let modifiers = [(SHIFT, "shift"), (OPTION, "option")];
            let down = modifiers.iter().filter(|(bit, _)| with & bit != 0);
            let flags = flags_of(down.map(|(_, name)| *name));
            for &code in &codes {
                let mut small = types(code, with).into_iter().flat_map(char::to_lowercase);
                if let (Some(character), None) = (small.next(), small.next())
                    && character >= ' '
                {
                    table.entry(character).or_insert(Stroke { code, flags });
                }
            }
        }
    }
    table
}

/// Apple has no other way to ask for the keyboard, and answers only the main
/// thread.
mod carbon {
    use super::*;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn TISCopyCurrentKeyboardLayoutInputSource() -> Option<NonNull<CFType>>;
        fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> Option<NonNull<CFType>>;
        fn TISGetInputSourceProperty(source: &CFType, name: &CFString) -> *const c_void;
        static kTISPropertyUnicodeKeyLayoutData: &'static CFString;
        fn LMGetKbdType() -> u8;
        fn UCKeyTranslate(
            layout: *const u8,
            code: u16,
            action: u16,
            modifiers: u32,
            keyboard: u32,
            options: u32,
            dead: *mut u32,
            room: c_ulong,
            length: *mut c_ulong,
            characters: *mut u16,
        ) -> i32;
    }

    const KEY_DOWN: u16 = 0;
    const NO_DEAD_KEYS: u32 = 1;

    pub enum Keyboard {
        Chosen,
        /// The one that would type Latin letters.
        Latin,
    }

    pub fn table(keyboard: Keyboard, _: MainThreadMarker) -> HashMap<char, Stroke> {
        // SAFETY: on the main thread, as they ask.
        let source = unsafe {
            match keyboard {
                Keyboard::Chosen => TISCopyCurrentKeyboardLayoutInputSource(),
                Keyboard::Latin => TISCopyCurrentASCIICapableKeyboardLayoutInputSource(),
            }
        };
        let Some(source) = source else { return HashMap::new() };
        // SAFETY: a call that copies gives us one to release.
        let source = unsafe { CFRetained::from_raw(source) };
        // SAFETY: the property is data, or nothing, and lives as long as `source`.
        let data = unsafe {
            TISGetInputSourceProperty(&source, kTISPropertyUnicodeKeyLayoutData)
                .cast::<CFData>()
                .as_ref()
        };
        // SAFETY: a plain call.
        let kind = u32::from(unsafe { LMGetKbdType() });
        data.map_or_else(HashMap::new, |layout| {
            super::table(|code, modifiers| translate(layout, code, modifiers, kind))
        })
    }

    fn translate(layout: &CFData, code: u16, modifiers: u32, keyboard: u32) -> Option<char> {
        let mut dead = 0;
        let mut length = 0;
        let mut characters = [0; 4];
        // SAFETY: the data is a keyboard layout, and there is room for as
        // many characters as it is told.
        let failed = unsafe {
            UCKeyTranslate(
                layout.byte_ptr(),
                code,
                KEY_DOWN,
                modifiers,
                keyboard,
                NO_DEAD_KEYS,
                ptr::from_mut(&mut dead),
                characters.len() as c_ulong,
                ptr::from_mut(&mut length),
                characters.as_mut_ptr(),
            )
        };
        (failed == 0 && length == 1).then(|| char::from_u32(characters[0].into()))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spanish(code: u16, with: u32) -> Option<char> {
        match (code, with) {
            (0, PLAIN) => Some('a'),
            (0, SHIFT) => Some('A'),
            (10, PLAIN) => Some('\\'),
            (29, PLAIN) => Some('0'),
            (30, PLAIN) => Some('+'),
            (26, SHIFT) => Some('/'),
            (29, SHIFT) => Some('='),
            (30, OPTION) => Some(']'),
            (33, OPTION) => Some('['),
            (19, x) if x == SHIFT | OPTION => Some('™'),
            (36, PLAIN) => Some('\r'),
            (75, PLAIN) => Some('/'),
            (81, PLAIN) => Some('='),
            (82, PLAIN) => Some('0'),
            _ => None,
        }
    }

    #[test]
    fn a_character_is_a_key_and_the_modifiers_it_needs() {
        let table = table(spanish);
        let stroke = |character| table.get(&character).copied();
        let key = |code, modifiers: &[&str]| {
            let flags = flags_of(modifiers.iter().copied());
            Some(Stroke { code, flags })
        };
        assert_eq!(stroke('a'), key(0, &[]));
        assert_eq!(stroke('A'), None, "shortcuts are written in small letters");
        assert_eq!(stroke('+'), key(30, &[]));
        assert_eq!(stroke('='), key(29, &["shift"]), "and not on the keypad");
        assert_eq!(stroke('/'), key(26, &["shift"]));
        assert_eq!(stroke('0'), key(29, &[]));
        assert_eq!(stroke('['), key(33, &["option"]));
        assert_eq!(stroke('™'), key(19, &["shift", "option"]));
        assert_eq!(stroke('\r'), None);
    }

    #[test]
    fn keys_with_a_name_are_in_the_same_place_everywhere() {
        let layout = Layout::default();
        assert_eq!(layout.stroke("return"), Some(Stroke { code: 36, flags: 0 }));
        assert_eq!(layout.stroke("cmd").unwrap().code, 55);
        assert_eq!(layout.stroke("a"), None, "nobody has read the keyboard");
        let layout = Layout::of(table(spanish), Shortcuts::default());
        assert_eq!(layout.stroke("a").unwrap().code, 0);
    }
}
