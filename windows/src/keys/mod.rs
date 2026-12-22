//! Keys, typed text and the wheel as Windows counts them, and how Drive mode
//! posts them. No call of Windows is made here, so any system can test it.
//!
//! The virtual-key table, the extended keys, the pointer's 65536 units, typing
//! as UTF-16 units and the wheel's range come from aievolutionpl's
//! Voice-control-agent, MIT licensed
//! (<https://github.com/aievolutionpl/Voice-control-agent/blob/main/LICENSE>).
//!
//! `SendInput` posts what the system takes for the user's: it moves the pointer
//! and goes to the window in front, so only Drive mode uses it. In Background
//! mode the app is asked through UI Automation, or gets messages of its own.

mod drive;
mod guard;
mod records;
mod typing;

use freefall_console::plan::LINES_PER_NOTCH;

pub use drive::{HeldLayout, drive};
pub use guard::{MODIFIER_VKS, held_vks, modifier_guard, require_on_target};
pub use records::{
    EXTRA_INFO, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_WHEEL,
    Record, VirtualScreen, let_go_records, records, release_records,
};
pub use typing::TypingWatch;

pub const VK_TAB: u16 = 0x09;

pub const VK_RETURN: u16 = 0x0D;

pub const WHEEL_DELTA: i64 = 120;

/// Wheel units for a count of scroll lines (positive up or left, as
/// `PlannedEvent::Scroll`): a notch of `WHEEL_DELTA` is three lines
/// (`LINES_PER_NOTCH`, Windows' default wheel scroll lines), so a line is 40
/// units and the brain's 120 px notch is one Windows notch. None past the
/// signed 16-bit range a wheel record or message carries.
pub fn wheel_units(lines: i64) -> Option<i16> {
    lines
        .checked_mul(WHEEL_DELTA / LINES_PER_NOTCH)
        .and_then(|units| i16::try_from(units).ok())
}

/// By the names the brain's lines have for them: what others call "enter" or
/// "ctrl" arrives as "return" and "control", and "delete" deletes backwards.
const NAMED: &[(&str, u16)] = &[
    ("delete", 0x08),
    ("tab", 0x09),
    ("return", 0x0D),
    ("capslock", 0x14),
    ("escape", 0x1B),
    ("space", 0x20),
    ("pageup", 0x21),
    ("pagedown", 0x22),
    ("end", 0x23),
    ("home", 0x24),
    ("left", 0x25),
    ("up", 0x26),
    ("right", 0x27),
    ("down", 0x28),
    ("forwarddelete", 0x2E),
    ("help", 0x2F),
    ("cmd", 0x5B),
    ("rightcmd", 0x5C),
    ("shift", 0xA0),
    ("rightshift", 0xA1),
    ("control", 0xA2),
    ("rightcontrol", 0xA3),
    ("option", 0xA4),
    ("rightoption", 0xA5),
    ("mute", 0xAD),
    ("volumedown", 0xAE),
    ("volumeup", 0xAF),
    ("nexttrack", 0xB0),
    ("previoustrack", 0xB1),
    ("playpause", 0xB3),
];

/// The keys of the extended part of the keyboard: the arrows and the block
/// above them, Delete, both Windows keys, right Ctrl and Alt, sound and music.
const EXTENDED: [u16; 19] = [
    0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2E, 0x5B, 0x5C, 0xA3, 0xA5, 0xAD, 0xAE, 0xAF, 0xB0, 0xB1, 0xB3,
];

pub fn is_extended(vk: u16) -> bool {
    EXTENDED.contains(&vk)
}

/// Sound and music: the key is for Windows, whatever window is in front.
pub fn is_media(vk: u16) -> bool {
    (0xAD..=0xB3).contains(&vk)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Vk {
    Code(u16),
    /// Punctuation: the code depends on the target window's keyboard layout
    /// (VkKeyScanExW). The real backend resolves it and must refuse a key
    /// that would need extra modifiers.
    NeedsLayout(char),
}

pub fn virtual_key(key: &str) -> Result<Vk, String> {
    if let Some((_, vk)) = NAMED.iter().find(|(name, _)| *name == key) {
        return Ok(Vk::Code(*vk));
    }
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u16>().ok())
        && (1..=12).contains(&n)
    {
        return Ok(Vk::Code(0x70 + n - 1));
    }
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => Ok(Vk::Code(c.to_ascii_uppercase() as u16)),
        (Some(c), None) => Ok(Vk::NeedsLayout(c)),
        _ => Err(format!("unsupported Windows key: {key}")),
    }
}

/// A VkKeyScanExW result for `c` (low byte the virtual key, high byte the
/// shift state; -1 when the layout has no key for it) to a virtual key.
/// Keys that need Shift, Ctrl or Alt on this layout are refused: the plan
/// presses exactly the keys it names.
pub fn layout_vk(c: char, scan: i16) -> Result<u16, String> {
    if scan == -1 {
        return Err(format!("key {c:?} is not on the target's keyboard layout"));
    }
    let [vk, shift] = (scan as u16).to_le_bytes();
    if shift & 0x07 != 0 {
        return Err(format!(
            "key {c:?} needs a modifier on the target's keyboard layout; use type \"{c}\""
        ));
    }
    Ok(vk as u16)
}

pub fn utf16_units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// One piece of typed text: a virtual key, or a UTF-16 unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typed {
    Key(u16),
    Unit(u16),
}

/// Typed text as Windows should receive it: line breaks as VK_RETURN (CRLF
/// is one) and tabs as VK_TAB, since most controls ignore a raw LF or TAB
/// unit; every other character as its UTF-16 units, surrogate pairs included.
pub fn typed(text: &str) -> Vec<Typed> {
    let mut out = Vec::new();
    let mut buf = [0u16; 2];
    for ch in text.replace("\r\n", "\n").chars() {
        match ch {
            '\n' | '\r' => out.push(Typed::Key(VK_RETURN)),
            '\t' => out.push(Typed::Key(VK_TAB)),
            _ => out.extend(ch.encode_utf16(&mut buf).iter().map(|&u| Typed::Unit(u))),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use freefall_lines::keys::KEYS;

    use super::*;

    #[test]
    fn named_letters_function_and_layout_keys() {
        assert_eq!(virtual_key("return").unwrap(), Vk::Code(0x0D));
        assert_eq!(virtual_key("cmd").unwrap(), Vk::Code(0x5B));
        assert_eq!(virtual_key("a").unwrap(), Vk::Code(0x41));
        assert_eq!(virtual_key("7").unwrap(), Vk::Code(0x37));
        assert_eq!(virtual_key("f12").unwrap(), Vk::Code(0x7B));
        assert_eq!(virtual_key(";").unwrap(), Vk::NeedsLayout(';'));
        assert!(virtual_key("f13").is_err());
        assert!(virtual_key("hyper").is_err());
        let extended = |key| matches!(virtual_key(key), Ok(Vk::Code(vk)) if is_extended(vk));
        assert!(extended("left") && extended("rightcontrol") && extended("forwarddelete") && extended("nexttrack"));
        assert!(!extended("a") && !extended("control") && !extended("delete"));
    }

    #[test]
    fn every_key_a_line_can_name_is_on_the_keyboard_but_a_few() {
        let unknown: Vec<_> = KEYS.iter().filter(|key| virtual_key(key).is_err()).collect();
        // A keyboard changes the brightness by itself: Windows has no code for it.
        assert_eq!(unknown, [&"brightnessup", &"brightnessdown", &"fn"]);
    }
}
