//! Key names (the brain's `press` grammar) to X keysyms, and pointer buttons
//! to X button numbers and evdev codes. Pure, so it is tested on any OS.
//!
//! XTest (X11 drive mode) needs a keycode: the backend looks the keysym up
//! in the keyboard map. The RemoteDesktop portal (Wayland drive mode) takes
//! the keysym itself.

use freefall_console::plan::{Button, LINES_PER_NOTCH};

/// By the names the brain's lines have for them: what others call "enter" or
/// "ctrl" arrives as "return" and "control", and "delete" deletes backwards.
const NAMED: &[(&str, u32)] = &[
    ("delete", 0xff08),
    ("tab", 0xff09),
    ("return", 0xff0d),
    ("escape", ESCAPE),
    ("forwarddelete", 0xffff),
    ("home", 0xff50),
    ("left", 0xff51),
    ("up", 0xff52),
    ("right", 0xff53),
    ("down", 0xff54),
    ("pageup", 0xff55),
    ("pagedown", 0xff56),
    ("end", 0xff57),
    ("help", 0xff6a),
    ("space", 0x0020),
    ("capslock", 0xffe5),
    ("shift", 0xffe1),
    ("rightshift", 0xffe2),
    ("control", 0xffe3),
    ("rightcontrol", 0xffe4),
    ("option", 0xffe9),
    ("rightoption", 0xffea),
    // The Super key.
    ("cmd", 0xffeb),
    ("rightcmd", 0xffec),
    // Those of XF86keysym.h.
    ("brightnessup", 0x1008ff02),
    ("brightnessdown", 0x1008ff03),
    ("volumedown", 0x1008ff11),
    ("mute", 0x1008ff12),
    ("volumeup", 0x1008ff13),
    ("playpause", 0x1008ff14),
    ("previoustrack", 0x1008ff16),
    ("nexttrack", 0x1008ff17),
];

pub const ESCAPE: u32 = 0xff1b;

/// Modifier keysyms: drive input must not start while the user holds one.
pub const MODIFIERS: [u32; 8] = [0xffe1, 0xffe2, 0xffe3, 0xffe4, 0xffe9, 0xffea, 0xffeb, 0xffec];

/// A keysym for one character: Latin-1 maps to itself, the rest of Unicode
/// to 0x0100_0000 + code point (the X convention).
pub fn char_keysym(c: char) -> Option<u32> {
    let cp = c as u32;
    match c {
        '\n' => Some(0xff0d),
        '\t' => Some(0xff09),
        _ if c.is_control() => None,
        _ if (0x20..=0x7e).contains(&cp) || (0xa0..=0xff).contains(&cp) => Some(cp),
        _ => Some(0x0100_0000 + cp),
    }
}

pub fn keysym(key: &str) -> Result<u32, String> {
    if let Some((_, keysym)) = NAMED.iter().find(|(name, _)| *name == key) {
        return Ok(*keysym);
    }
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u32>().ok())
        && (1..=12).contains(&n)
    {
        return Ok(0xffbe + n - 1);
    }
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => char_keysym(c),
        _ => None,
    }
    .ok_or_else(|| format!("unsupported Linux key: {key}"))
}

/// X core pointer button numbers. Scroll is 4/5 (vertical) and 6/7 (horizontal).
pub fn x_button(b: Button) -> u8 {
    match b {
        Button::Left => 1,
        Button::Middle => 2,
        Button::Right => 3,
    }
}

/// Wheel lines (positive up or left, as `PlannedEvent::Scroll`) as X button
/// clicks: 4 up, 5 down, 6 left, 7 right. A click is one notch, three lines
/// (`LINES_PER_NOTCH`, the brain's 120 px `NOTCH_PX`), rounded to the nearest
/// notch, at least one for any non-zero distance and at most 100.
pub fn scroll_buttons(dx: i64, dy: i64) -> Vec<(u8, u32)> {
    let notches = |lines: i64| {
        let n = lines.unsigned_abs().saturating_add(LINES_PER_NOTCH as u64 / 2) / LINES_PER_NOTCH as u64;
        n.clamp(1, 100) as u32
    };
    let mut out = Vec::new();
    if dy != 0 {
        out.push((if dy > 0 { 4 } else { 5 }, notches(dy)));
    }
    if dx != 0 {
        out.push((if dx > 0 { 6 } else { 7 }, notches(dx)));
    }
    out
}

/// linux/input-event-codes.h BTN_LEFT, BTN_RIGHT, BTN_MIDDLE (the RemoteDesktop portal).
pub fn evdev_button(b: Button) -> i32 {
    match b {
        Button::Left => 0x110,
        Button::Right => 0x111,
        Button::Middle => 0x112,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_a_line_can_name_is_on_the_keyboard_but_the_one_of_a_mac() {
        let missing: Vec<_> = freefall_lines::keys::KEYS
            .iter()
            .filter(|name| keysym(name).is_err())
            .collect();
        assert_eq!(missing, [&"fn"]);
        assert_eq!(keysym("delete"), Ok(0xff08), "backwards");
        assert_eq!(keysym("playpause"), Ok(0x1008_ff14));
        assert_eq!(keysym("f12"), Ok(0xffc9));
        assert!(keysym("f13").is_err());
        assert!(
            ["shift", "rightcontrol", "option", "cmd"]
                .map(keysym)
                .iter()
                .flatten()
                .all(|key| MODIFIERS.contains(key))
        );
    }

    #[test]
    fn a_character_is_its_own_key() {
        assert_eq!((keysym("a"), keysym("/")), (Ok(0x61), Ok(0x2f)));
        assert_eq!(char_keysym('é'), Some(0xe9));
        assert_eq!(char_keysym('€'), Some(0x0100_20ac));
        assert_eq!(char_keysym('\u{7}'), None);
    }

    #[test]
    fn three_lines_are_one_click_of_the_wheel() {
        // Positive up and left.
        assert_eq!(scroll_buttons(0, 9), vec![(4, 3)]);
        assert_eq!(scroll_buttons(-2, -1), vec![(5, 1), (7, 1)]);
        assert_eq!(scroll_buttons(-5, 0), vec![(7, 2)]);
        assert_eq!(scroll_buttons(0, i64::MIN), vec![(5, 100)]);
    }

    #[test]
    fn buttons_have_the_numbers_of_x11_and_of_the_kernel() {
        assert_eq!(x_button(Button::Right), 3);
        assert_eq!(evdev_button(Button::Left), 0x110);
    }
}
