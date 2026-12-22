//! The keys as macOS numbers them, and what an event says of those that change others.

use freefall_lines::keys::unside;
use objc2_core_graphics::CGEventFlags;

/// Each key by its name in a line, or by what is on it on an American keyboard. No line presses those after F12.
#[rustfmt::skip]
const PLACES: [(&str, u16); 96] = [
    ("a", 0), ("b", 11), ("c", 8), ("d", 2), ("e", 14), ("f", 3), ("g", 5), ("h", 4), ("i", 34), ("j", 38), ("k", 40),
    ("l", 37), ("m", 46), ("n", 45), ("o", 31), ("p", 35), ("q", 12), ("r", 15), ("s", 1), ("t", 17), ("u", 32),
    ("v", 9), ("w", 13), ("x", 7), ("y", 16), ("z", 6),
    ("0", 29), ("1", 18), ("2", 19), ("3", 20), ("4", 21), ("5", 23), ("6", 22), ("7", 26), ("8", 28), ("9", 25),
    ("=", 24), ("+", 24), ("-", 27), ("]", 30), ("[", 33), ("'", 39), (";", 41), ("\\", 42), (",", 43), ("/", 44),
    (".", 47), ("`", 50),
    ("return", 36), ("tab", 48), ("space", 49), ("delete", 51), ("forwarddelete", 117), ("escape", 53),
    ("left", 123), ("right", 124), ("up", 126), ("down", 125),
    ("home", 115), ("end", 119), ("pageup", 116), ("pagedown", 121),
    ("f1", 122), ("f2", 120), ("f3", 99), ("f4", 118), ("f5", 96), ("f6", 97), ("f7", 98), ("f8", 100), ("f9", 101),
    ("f10", 109), ("f11", 103), ("f12", 111), ("f13", 105), ("f14", 107), ("f15", 113), ("f16", 106), ("f17", 64),
    ("f18", 79), ("f19", 80), ("f20", 90),
    ("help", 114), ("capslock", 57), ("volumeup", 72), ("volumedown", 73), ("mute", 74),
    ("cmd", 55), ("shift", 56), ("option", 58), ("control", 59), ("fn", 63),
    ("rightcmd", 54), ("rightshift", 60), ("rightoption", 61), ("rightcontrol", 62),
];

/// The keys for the Mac itself, by the numbers of `NX_KEYTYPE_…` in `IOKit/hidsystem/ev_keymap.h`.
const MEDIA: [(&str, u8); 8] = [
    ("volumeup", 0),
    ("volumedown", 1),
    ("brightnessup", 2),
    ("brightnessdown", 3),
    ("mute", 7),
    ("playpause", 16),
    ("nexttrack", 17),
    ("previoustrack", 18),
];

/// A character may be somewhere else on the user's keyboard, as [`crate::Layout`] knows.
pub fn code(name: &str) -> Option<u16> {
    PLACES.iter().find(|(key, _)| *key == name).map(|(_, code)| *code)
}

pub fn name(code: u16) -> Option<&'static str> {
    PLACES.iter().find(|(_, place)| *place == code).map(|(key, _)| *key)
}

pub fn media_code(name: &str) -> Option<u8> {
    MEDIA.iter().find(|(key, _)| *key == name).map(|(_, code)| *code)
}

/// What an event says while these are down (`CGEventFlags`). It does not tell left from right.
pub fn flags_of<'a>(keys: impl IntoIterator<Item = &'a str>) -> u64 {
    let flag = |key| match unside(key) {
        "shift" => CGEventFlags::MaskShift.0,
        "control" => CGEventFlags::MaskControl.0,
        "option" => CGEventFlags::MaskAlternate.0,
        "cmd" => CGEventFlags::MaskCommand.0,
        "fn" => CGEventFlags::MaskSecondaryFn.0,
        _ => 0,
    };
    keys.into_iter().fold(0, |flags, key| flags | flag(key))
}

#[cfg(test)]
mod tests {
    use freefall_lines::keys::{KEYS, is_media};

    use super::*;

    #[test]
    fn every_key_of_a_line_has_a_place_or_is_for_the_mac_itself() {
        for key in KEYS {
            assert!(code(key).is_some() || is_media(key), "{key}");
            assert_eq!(media_code(key).is_some(), is_media(key), "{key}");
        }
        assert_eq!((name(36), name(24), name(200)), (Some("return"), Some("="), None));
    }

    #[test]
    fn an_event_says_which_keys_change_others() {
        assert_eq!(flags_of(["shift", "a", "rightcmd"]), 0x12_0000);
        assert_eq!(flags_of(["right", "return"]), 0);
    }
}
