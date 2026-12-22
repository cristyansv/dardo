//! A key with modifiers that works in every app, and which ones the user can
//! have.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use freefall_lines::keys::{KEY_NAMES, key_code, normalize_key};
use serde::{Deserialize, Serialize};

/// In the order macOS shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Modifier {
    Control,
    Option,
    Shift,
    Command,
}

impl Modifier {
    pub const ALL: [Modifier; 4] = [Modifier::Control, Modifier::Option, Modifier::Shift, Modifier::Command];

    /// Its key in a line of the agent, its symbol and its name.
    fn names(self) -> (&'static str, char, &'static str) {
        match self {
            Modifier::Control => ("control", '⌃', "Control"),
            Modifier::Option => ("option", '⌥', "Option"),
            Modifier::Shift => ("shift", '⇧', "Shift"),
            Modifier::Command => ("cmd", '⌘', "Command"),
        }
    }
}

/// In the settings it is `control+shift+space`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Shortcut {
    /// The place of the key, as macOS numbers them.
    pub code: u16,
    pub modifiers: BTreeSet<Modifier>,
}

/// Keys that no line of the agent presses.
const MORE_KEYS: [(&str, u16); 8] = [
    ("f13", 105),
    ("f14", 107),
    ("f15", 113),
    ("f16", 106),
    ("f17", 64),
    ("f18", 79),
    ("f19", 80),
    ("f20", 90),
];

/// What macOS and nearly every app do with them.
const TAKEN: [(&str, &str); 35] = [
    ("cmd+space", "Spotlight"),
    ("option+cmd+space", "Finder search"),
    ("control+cmd+space", "Emoji & Symbols"),
    ("cmd+tab", "the app switcher"),
    ("shift+cmd+tab", "the app switcher"),
    ("cmd+`", "switching windows"),
    ("cmd+q", "Quit"),
    ("shift+cmd+q", "Log Out"),
    ("control+cmd+q", "Lock Screen"),
    ("cmd+w", "Close Window"),
    ("cmd+h", "Hide"),
    ("option+cmd+h", "Hide Others"),
    ("cmd+m", "Minimize"),
    ("cmd+,", "Settings in every app"),
    ("control+cmd+f", "Full Screen"),
    ("cmd+c", "Copy"),
    ("cmd+v", "Paste"),
    ("cmd+x", "Cut"),
    ("cmd+z", "Undo"),
    ("shift+cmd+z", "Redo"),
    ("cmd+a", "Select All"),
    ("cmd+s", "Save"),
    ("cmd+p", "Print"),
    ("cmd+n", "New"),
    ("cmd+o", "Open"),
    ("cmd+f", "Find"),
    ("cmd+t", "New Tab"),
    ("shift+cmd+3", "Screenshot"),
    ("shift+cmd+4", "Screenshot"),
    ("shift+cmd+5", "Screenshot"),
    ("shift+cmd+/", "Help"),
    ("control+up", "Mission Control"),
    ("control+down", "App Exposé"),
    ("control+left", "switching Spaces"),
    ("control+right", "switching Spaces"),
];

impl Shortcut {
    /// Hold it to talk.
    pub fn talk() -> Shortcut {
        Shortcut::of("control+space")
    }

    /// To talk where macOS changes the keyboard with the other one.
    pub fn talk_elsewhere() -> Shortcut {
        Shortcut::of("control+shift+space")
    }

    /// Opens the box to write in, from any app.
    pub fn open() -> Shortcut {
        Shortcut::of("shift+cmd+space")
    }

    fn of(text: &str) -> Shortcut {
        text.parse().expect("a test reads them")
    }

    /// For a screen reader: "Control, Shift and Space".
    pub fn words(&self) -> String {
        let modifiers: Vec<_> = self.modifiers.iter().map(|m| m.names().2).collect();
        match modifiers.is_empty() {
            true => self.shown_key(),
            false => format!("{} and {}", modifiers.join(", "), self.shown_key()),
        }
    }

    /// Why the user cannot have it. `others`: what they already use in
    /// Freefall.
    pub fn refusal(&self, others: &[Shortcut]) -> Option<String> {
        let key = self.key();
        if key == "escape" {
            return Some("Esc is kept for stopping: Esc twice always stops everything.".into());
        }
        if others.contains(self) {
            return Some(format!(
                "{self} is already a Freefall shortcut. Each one needs its own keys."
            ));
        }
        let types = self.modifiers.iter().all(|m| *m == Modifier::Shift);
        let function_key = key.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok());
        if types && !function_key {
            return Some("Add ⌃, ⌥ or ⌘ so normal typing never triggers it.".into());
        }
        let text = String::from(self.clone());
        let (_, what) = TAKEN.iter().find(|(taken, _)| *taken == text)?;
        Some(format!("{self} is used by macOS for {what}."))
    }

    fn key(&self) -> Cow<'static, str> {
        let mut known = KEY_NAMES
            .iter()
            .copied()
            .filter(|name| key_code(name) == Some(self.code));
        let more = MORE_KEYS
            .iter()
            .find(|(_, code)| *code == self.code)
            .map(|(name, _)| *name);
        match known.next().or(more) {
            Some(name) => name.into(),
            None => format!("key{}", self.code).into(),
        }
    }

    fn shown_key(&self) -> String {
        let key = self.key();
        match &*key {
            "escape" => "Esc".into(),
            "forwarddelete" => "Fwd Delete".into(),
            "pageup" => "Page Up".into(),
            "pagedown" => "Page Down".into(),
            "left" => "←".into(),
            "right" => "→".into(),
            "down" => "↓".into(),
            "up" => "↑".into(),
            _ => match key.strip_prefix("key") {
                Some(code) => format!("Key {code}"),
                None => key[..1].to_uppercase() + &key[1..],
            },
        }
    }
}

/// As macOS writes it: "⌃⇧Space".
impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let modifiers: String = self.modifiers.iter().map(|m| m.names().1).collect();
        write!(f, "{modifiers}{}", self.shown_key())
    }
}

impl From<Shortcut> for String {
    fn from(shortcut: Shortcut) -> String {
        let modifiers = shortcut.modifiers.iter().map(|m| m.names().0);
        let mut text: String = modifiers.flat_map(|name| [name, "+"]).collect();
        text.push_str(&shortcut.key());
        text
    }
}

impl TryFrom<String> for Shortcut {
    type Error = String;

    fn try_from(text: String) -> Result<Shortcut, String> {
        text.parse()
    }
}

impl FromStr for Shortcut {
    type Err = String;

    fn from_str(text: &str) -> Result<Shortcut, String> {
        let unknown = || format!("{text:?} is not a shortcut");
        let mut modifiers = BTreeSet::new();
        let mut codes = vec![];
        for part in text.split('+') {
            let name = normalize_key(part, false).unwrap_or_else(|| part.to_lowercase());
            match Modifier::ALL.into_iter().find(|m| m.names().0 == name) {
                Some(modifier) => drop(modifiers.insert(modifier)),
                None => codes.push(code(&name).ok_or_else(unknown)?),
            }
        }
        match codes[..] {
            [code] => Ok(Shortcut { code, modifiers }),
            _ => Err(unknown()),
        }
    }
}

fn code(key: &str) -> Option<u16> {
    let more = || MORE_KEYS.iter().find(|(name, _)| *name == key).map(|(_, code)| *code);
    let number = || key.strip_prefix("key")?.parse().ok();
    key_code(key).or_else(more).or_else(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_written_and_shown() {
        for (text, shown, words) in [
            ("ctrl+space", "⌃Space", "Control and Space"),
            ("cmd+option+k", "⌥⌘K", "Option, Command and K"),
            ("control+option+cmd+.", "⌃⌥⌘.", "Control, Option, Command and ."),
            ("f13", "F13", "F13"),
            ("cmd+left", "⌘←", "Command and ←"),
            ("cmd+key10", "⌘Key 10", "Command and Key 10"),
        ] {
            let shortcut = Shortcut::of(text);
            assert_eq!((&*shortcut.to_string(), &*shortcut.words()), (shown, words));
            let json = serde_json::to_string(&shortcut).unwrap();
            assert_eq!(serde_json::from_str::<Shortcut>(&json).unwrap(), shortcut);
        }
        let talk = Shortcut {
            code: 49,
            modifiers: [Modifier::Control].into(),
        };
        assert_eq!(Shortcut::talk(), talk);
        assert_eq!(serde_json::to_string(&talk).unwrap(), "\"control+space\"");
        for bad in ["cmd+shift", "a+b", "", "cmd+nothing"] {
            assert!(bad.parse::<Shortcut>().is_err(), "{bad}");
        }
    }

    #[test]
    fn what_something_else_needs_is_refused() {
        let why = |text: &str| Shortcut::of(text).refusal(&[Shortcut::talk()]).expect(text);
        for (text, what) in TAKEN {
            assert!(why(text).ends_with(&format!("is used by macOS for {what}.")), "{text}");
        }
        assert_eq!(why("cmd+space"), "⌘Space is used by macOS for Spotlight.");
        assert!(why("control+escape").contains("Esc twice"));
        assert!(why("k").contains("normal typing") && why("shift+k").contains("normal typing"));
        assert!(why("control+space").contains("already a Freefall shortcut"));
        for fine in ["f13", "option+cmd+k", "control+option+cmd+.", "control+shift+space"] {
            assert_eq!(Shortcut::of(fine).refusal(&[Shortcut::talk()]), None);
        }
        assert_eq!(Shortcut::open().refusal(&[Shortcut::talk_elsewhere()]), None);
    }
}
