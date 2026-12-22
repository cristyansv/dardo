//! Where macOS puts a shortcut when the user's keyboard has no key for its
//! sign. "Back" is cmd+[. A Spanish keyboard types "[" only with option, so
//! there the menus of every app have it at cmd+ñ, and nothing is at cmd+[.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, PoisonError};

use freefall_lines::keys::{KEYS, Key, is_modifier, unside};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::NSEventModifierFlags;
use objc2_foundation::NSString;

/// A sign, and whether shift is down with it.
type Place = (Key, bool);

/// The signs that are somewhere else on this keyboard, and where.
#[derive(Default)]
pub struct Shortcuts(HashMap<Place, Place>);

impl Shortcuts {
    pub fn read(main: MainThreadMarker) -> Shortcuts {
        Shortcuts::of(|sign, shift| appkit::place(sign, shift, main))
    }

    /// `place`: the character that menus have for a sign, and whether with
    /// shift. Letters stay where they are.
    pub fn of(place: impl Fn(Key, bool) -> Option<(char, bool)>) -> Shortcuts {
        let is_sign = |key: &&Key| key.len() == 1 && !key.starts_with(|c: char| c.is_ascii_alphabetic());
        let signs = KEYS.iter().filter(is_sign);
        let places = signs.flat_map(|sign| [(*sign, false), (*sign, true)]);
        let moved = places.filter_map(|was| {
            let (character, shift) = place(was.0, was.1)?;
            let is = (name_of(character), shift);
            (is != was).then_some((was, is))
        });
        Shortcuts(moved.collect())
    }

    /// The keys that menus have for these. `None`: the same ones.
    pub fn moved(&self, keys: &[Key]) -> Option<Vec<Key>> {
        let (modifiers, others): (Vec<Key>, Vec<Key>) = keys.iter().partition(|key| is_modifier(key));
        let is_down = |name| modifiers.iter().any(|key| unside(key) == name);
        let ([sign], true) = (&others[..], is_down("cmd")) else {
            return None;
        };
        let (sign, shift) = self.0.get(&(*sign, is_down("shift")))?;
        let others = modifiers.iter().filter(|key| unside(key) != "shift").copied();
        Some(others.chain(shift.then_some("shift")).chain([*sign]).collect())
    }
}

/// The name of a key that not every keyboard has. It stays, as those of the
/// others do.
fn name_of(character: char) -> Key {
    static NAMES: Mutex<BTreeMap<char, Key>> = Mutex::new(BTreeMap::new());
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    names.entry(character).or_insert_with(|| character.to_string().leak())
}

/// What AppKit does with the shortcuts in the menus of every app. It has no
/// public name for it.
mod appkit {
    use super::*;

    /// `None`: this macOS does it in another way.
    pub fn place(sign: Key, shift: bool, _: MainThreadMarker) -> Option<(char, bool)> {
        type Asked<'a> = (&'a NSString, NSEventModifierFlags, Option<&'a AnyObject>);
        let class = AnyClass::get(c"NSKeyboardShortcut")?;
        let ask = sel!(localizedShortcutWithKeyEquivalent:modifierMask:withAttributes:);
        class.metaclass().verify_sel::<Asked, *mut AnyObject>(ask).ok()?;
        class.verify_sel::<(), *mut NSString>(sel!(keyEquivalent)).ok()?;
        class.verify_sel::<(), NSEventModifierFlags>(sel!(modifierMask)).ok()?;
        let held = match shift {
            true => NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
            false => NSEventModifierFlags::Command,
        };
        let sign = NSString::from_str(sign);
        // SAFETY: the class has these methods, with these types.
        let (character, held) = unsafe {
            let there: Option<Retained<AnyObject>> = msg_send![
                class,
                localizedShortcutWithKeyEquivalent: &*sign,
                modifierMask: held,
                withAttributes: None::<&AnyObject>,
            ];
            let there = there?;
            let character: Option<Retained<NSString>> = msg_send![&there, keyEquivalent];
            let held: NSEventModifierFlags = msg_send![&there, modifierMask];
            (character?.to_string().to_lowercase(), held)
        };
        let mut characters = character.chars();
        let alone = characters.next().filter(|_| characters.next().is_none());
        Some((alone?, held.contains(NSEventModifierFlags::Shift)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As macOS answers on a Spanish keyboard.
    fn spanish(sign: Key, shift: bool) -> Option<(char, bool)> {
        Some(match (sign, shift) {
            ("[", _) => ('ñ', shift),
            ("]", _) => ('´', shift),
            ("=", false) => ('*', false),
            ("=", true) => ('+', false),
            _ => (sign.chars().next().unwrap(), shift),
        })
    }

    #[test]
    fn a_shortcut_is_where_the_menus_have_its_sign() {
        let shortcuts = Shortcuts::of(spanish);
        for (keys, there) in [
            (vec!["cmd", "["], Some(vec!["cmd", "ñ"])),
            (vec!["shift", "cmd", "]"], Some(vec!["cmd", "shift", "´"])),
            (vec!["cmd", "option", "["], Some(vec!["cmd", "option", "ñ"])),
            (vec!["rightcmd", "["], Some(vec!["rightcmd", "ñ"])),
            (vec!["cmd", "="], Some(vec!["cmd", "*"])),
            (vec!["cmd", "rightshift", "="], Some(vec!["cmd", "+"])),
            (vec!["cmd", "-"], None),
            (vec!["cmd", "shift", "3"], None),
            (vec!["cmd", "c"], None),
            (vec!["cmd", "tab"], None),
            (vec!["cmd", "[", "]"], None),
            // Without cmd it is no shortcut of a menu, or the sign itself.
            (vec!["control", "["], None),
            (vec!["["], None),
        ] {
            assert_eq!(shortcuts.moved(&keys), there, "{keys:?}");
        }
    }

    #[test]
    fn a_character_has_one_name() {
        assert_eq!(name_of('ñ'), "ñ");
        assert!(std::ptr::eq(name_of('ñ'), name_of('ñ')));
    }
}
