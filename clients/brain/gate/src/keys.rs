//! Key names as the gate reads them, and which keys and buttons are down.
//!
//! The names and `normalize_key` are the line parser's (`freefall_lines::keys`);
//! `strip` and `lower` read characters as Python does (`freefall_pycompat`).
//! `tests/parity.rs` checks every name, alias and swept code point of a
//! client's report against Python.

use std::collections::BTreeSet;

use freefall_lines::Command;
use freefall_lines::keys::normalize_key;
use freefall_pycompat::text::{lower, strip};

/// Space and Return press whatever has keyboard focus.
pub const FOCUS_KEYS: &[&str] = &["return", "space"];
/// Alone they only move around.
pub const SAFE_KEYS: &[&str] = &[
    "up", "down", "left", "right", "tab", "escape", "pageup", "pagedown", "home", "end",
];
pub const MODIFIER_KEYS: &[&str] = &["cmd", "control", "option", "shift", "fn"];
/// Held down, they turn every typed character into a shortcut.
pub const CHORD_MODIFIERS: &[&str] = &["cmd", "control", "option"];
/// Characters that type as Return: line feed, carriage return, Enter
/// (U+0003), vertical tab, form feed, the file/group/record separators, next
/// line, and the Unicode line and paragraph separators.
pub const LINE_BREAKS: &[char] = &[
    '\n', '\r', '\x03', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
];

pub fn has_line_break(text: &str) -> bool {
    text.contains(LINE_BREAKS)
}

/// rightcmd -> cmd: a right-hand modifier counts as the modifier.
pub(crate) fn unside(key: &str) -> &str {
    key.strip_prefix("right").filter(|rest| !rest.is_empty()).unwrap_or(key)
}

/// A client's held-key name as the gate names it. mouse_left is the mouse;
/// the Windows and Linux clients send ctrl, alt and win, which are control,
/// option and cmd; a side is dropped (rightctrl is control). A name
/// `normalize_key` does not know stays as sent, stripped and lowercased.
/// `windows_keys`: the literal Delete key is forward delete, as on Windows.
pub fn reported_name(name: &str, windows_keys: bool) -> String {
    let k = lower(strip(name));
    if k.starts_with("mouse") {
        return "mouse".into();
    }
    let k = normalize_key(&k, windows_keys).unwrap_or(k);
    unside(&k).to_owned()
}

/// The key a typed character goes down as, for shortcuts under held keys.
pub fn typed_key(ch: char) -> String {
    match ch {
        _ if LINE_BREAKS.contains(&ch) => "return".into(),
        ' ' => "space".into(),
        '\t' => "tab".into(),
        // Python's ch.lower(): U+1C89 stays (Rust's newer Unicode lowers it).
        _ => lower(ch.encode_utf8(&mut [0; 4])),
    }
}

/// `press` or `hold` of Space or Return.
pub fn is_focus_key(cmd: &Command) -> bool {
    match cmd.verb.as_str() {
        "press" => cmd.keys().any(|k| FOCUS_KEYS.contains(&k)),
        "hold" => FOCUS_KEYS.contains(&cmd.key()),
        _ => false,
    }
}

/// The keys and buttons down while a line runs, whoever holds them: a line
/// planned before it, a line that ran, or the user as the client reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held {
    keys: BTreeSet<String>,
    mouse: bool,
}

impl<S: AsRef<str>> FromIterator<S> for Held {
    fn from_iter<T: IntoIterator<Item = S>>(names: T) -> Held {
        let mut keys: BTreeSet<String> = names.into_iter().map(|k| unside(k.as_ref()).to_owned()).collect();
        let mouse = keys.remove("mouse");
        Held { keys, mouse }
    }
}

impl Held {
    pub fn mouse(&self) -> bool {
        self.mouse
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && !self.mouse
    }

    pub(crate) fn has(&self, key: &str) -> bool {
        self.keys.contains(key)
    }

    /// Typed characters go down as shortcuts, not as text.
    pub fn makes_chords(&self) -> bool {
        CHORD_MODIFIERS.iter().any(|k| self.has(k))
    }

    /// The keys down together once `keys` go down too.
    fn with<'a>(&self, keys: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
        let more = keys.into_iter().map(|k| unside(k).to_owned());
        self.keys.iter().cloned().chain(more).collect()
    }

    /// The keys a `press` or a key `hold` puts down together with these:
    /// `hold cmd` then `press return` is Cmd+Return. Empty for other lines.
    pub fn with_line(&self, cmd: &Command) -> BTreeSet<String> {
        match cmd.verb.as_str() {
            "press" => self.with(cmd.keys()),
            "hold" if cmd.key() != "mouse" => self.with([cmd.key()]),
            _ => BTreeSet::new(),
        }
    }

    /// The shortcuts a line presses: its keys with these, or one per typed
    /// character when these turn text into shortcuts (`hold cmd`,
    /// `hold shift`, `type "d"` is Cmd+Shift+D).
    pub(crate) fn chords<'a>(&'a self, cmd: &'a Command) -> impl Iterator<Item = BTreeSet<String>> + 'a {
        let text = if types_text(cmd) && self.makes_chords() {
            cmd.text()
        } else {
            ""
        };
        let typed = text.chars().map(|c| self.with([typed_key(c).as_str()]));
        let pressed = Some(self.with_line(cmd)).filter(|keys| fires(cmd, keys));
        typed.chain(pressed)
    }
}

/// A shortcut fires once a key that is no modifier is down with it: holding
/// cmd alone does nothing yet, but cmd joining a held delete repeats as
/// Cmd+Delete.
fn fires(cmd: &Command, keys: &BTreeSet<String>) -> bool {
    if cmd.verb == "hold" && is_modifier(cmd) {
        return keys.iter().any(|k| !MODIFIER_KEYS.contains(&k.as_str()));
    }
    !keys.is_empty()
}

/// The parser marks a held modifier.
pub(crate) fn is_modifier(cmd: &Command) -> bool {
    cmd.args.get("modifier").and_then(serde_json::Value::as_bool) == Some(true)
}

pub(crate) fn types_text(cmd: &Command) -> bool {
    matches!(cmd.verb.as_str(), "type" | "el_type")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::line;

    #[test]
    fn client_names_become_gate_names() {
        for (sent, want) in [
            ("ctrl", "control"),
            ("alt", "option"),
            ("win", "cmd"),
            ("RightCtrl", "control"),
            (" rightalt ", "option"),
            ("mouse_left", "mouse"),
            ("Mouse", "mouse"),
            ("shift", "shift"),
            ("q", "q"),
            ("Weird Key", "weird key"),
            ("\u{1c}ctrl\u{1f}", "control"),
            ("X\u{1c89}", "x\u{1c89}"),
        ] {
            assert_eq!(reported_name(sent, false), want, "{sent:?}");
        }
        assert_eq!(reported_name("delete", true), "forwarddelete");
        assert_eq!(reported_name("delete", false), "delete");
    }

    #[test]
    fn held_keys_lose_their_side_and_the_mouse_is_no_key() {
        let held: Held = ["rightcmd", "right", "mouse"].into_iter().collect();
        assert!(held.has("cmd") && held.has("right") && held.mouse() && held.makes_chords());
        let shift: Held = ["shift"].into_iter().collect();
        assert!(!shift.makes_chords() && !shift.is_empty() && !shift.mouse());
        assert!(Held::default().is_empty());
    }

    fn chords(held: &[&str], text: &str) -> Vec<String> {
        let held: Held = held.iter().collect();
        let join = |keys: BTreeSet<String>| keys.into_iter().collect::<Vec<_>>().join("+");
        held.chords(&line(text)).map(join).collect()
    }

    #[test]
    fn a_line_presses_its_keys_with_the_held_ones() {
        for (held, text, want) in [
            (&[][..], "press rightcmd+q", &["cmd+q"][..]),
            (&["cmd"], "press return", &["cmd+return"]),
            (&["cmd", "mouse"], "hold q", &["cmd+q"]),
            (&[], "hold cmd", &[]),
            (&["shift"], "hold cmd", &[]),
            (&["delete"], "hold cmd", &["cmd+delete"]),
            (&["cmd"], "hold mouse", &[]),
            (
                &["cmd", "shift"],
                "type \"D\\t \"",
                &["cmd+d+shift", "cmd+shift+tab", "cmd+shift+space"],
            ),
            (&["shift"], "type \"d\"", &[]),
            (&["cmd"], "click 10 10", &[]),
        ] {
            assert_eq!(chords(held, text), want, "{held:?} {text}");
        }
    }
}
