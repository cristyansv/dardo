//! What the user presses in any app, and which keys they can have for it.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use freefall_hands::keys;
use freefall_lines::keys::key;
use freefall_stage::keys::{Cap, Keys};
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

    pub fn cap(self) -> Cap {
        let (_, sign, name) = self.names();
        Cap {
            sign: Some(sign),
            name: name.to_lowercase(),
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

/// It mutes and unmutes, and held while muted it is there to say one thing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TalkKey {
    ControlTwice,
    Keys(Shortcut),
}

/// What macOS and nearly every app do with them.
const TAKEN: [(&str, &str); 37] = [
    ("cmd+space", "Spotlight"),
    ("control+space", "switching the keyboard"),
    ("control+option+space", "switching the keyboard"),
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

    /// Its keys as they are on the keyboard.
    pub fn caps(&self) -> Vec<Cap> {
        let name = self.shown_key();
        // A letter is a capital there, and a word has none.
        let is_word = name.chars().count() > 1 && !is_function_key(&self.key());
        let name = if is_word { name.to_lowercase() } else { name };
        let modifiers = self.modifiers.iter().map(|modifier| modifier.cap());
        modifiers.chain([Cap { sign: None, name }]).collect()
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
        if types && !is_function_key(&key) {
            return Some("Add ⌃, ⌥ or ⌘ so normal typing never triggers it.".into());
        }
        let text = String::from(self.clone());
        let (_, what) = TAKEN.iter().find(|(taken, _)| *taken == text)?;
        Some(format!("{self} is used by macOS for {what}."))
    }

    fn key(&self) -> Cow<'static, str> {
        match keys::name(self.code) {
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

impl TalkKey {
    /// Without signs, as in [`Shortcut::words`].
    pub fn words(&self) -> String {
        match self {
            TalkKey::ControlTwice => self.to_string(),
            TalkKey::Keys(keys) => keys.words(),
        }
    }

    /// As they are on the keyboard.
    pub fn keys(&self) -> Keys {
        match self {
            TalkKey::ControlTwice => Keys::Twice(Modifier::Control.cap()),
            TalkKey::Keys(keys) => Keys::Together(keys.caps()),
        }
    }
}

impl fmt::Display for TalkKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TalkKey::ControlTwice => f.write_str("Control twice"),
            TalkKey::Keys(keys) => keys.fmt(f),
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
            let part = part.to_lowercase();
            let name = key(&part, false).unwrap_or(&part);
            match Modifier::ALL.into_iter().find(|m| m.names().0 == name) {
                Some(modifier) => drop(modifiers.insert(modifier)),
                None => codes.push(code(name).ok_or_else(unknown)?),
            }
        }
        match codes[..] {
            [code] => Ok(Shortcut { code, modifiers }),
            _ => Err(unknown()),
        }
    }
}

fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok())
}

fn code(key: &str) -> Option<u16> {
    let number = || key.strip_prefix("key")?.parse().ok();
    keys::code(key).or_else(number)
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
        let open = Shortcut {
            code: 49,
            modifiers: [Modifier::Command, Modifier::Shift].into(),
        };
        assert_eq!(Shortcut::open(), open);
        assert_eq!(serde_json::to_string(&open).unwrap(), "\"shift+cmd+space\"");
        let keys = TalkKey::Keys(open);
        assert_eq!(
            (&*keys.to_string(), &*keys.words()),
            ("⇧⌘Space", "Shift, Command and Space")
        );
        assert_eq!(TalkKey::ControlTwice.words(), "Control twice");
        for bad in ["cmd+shift", "a+b", "", "cmd+nothing"] {
            assert!(bad.parse::<Shortcut>().is_err(), "{bad}");
        }
    }

    #[test]
    fn its_keys_are_named_as_on_the_keyboard() {
        for (text, printed) in [
            ("option+space", "⌥option space"),
            ("cmd+shift+option+ctrl+k", "⌃control ⌥option ⇧shift ⌘command K"),
            ("cmd+.", "⌘command ."),
            ("option+f13", "⌥option F13"),
            ("cmd+left", "⌘command ←"),
            ("cmd+escape", "⌘command esc"),
        ] {
            let caps = Shortcut::of(text).caps().into_iter();
            let caps = caps.map(|Cap { sign, name }| sign.map_or(name.clone(), |sign| format!("{sign}{name}")));
            assert_eq!(caps.collect::<Vec<_>>().join(" "), printed);
        }
        assert_eq!(TalkKey::ControlTwice.keys(), Keys::Twice(Modifier::Control.cap()));
    }

    #[test]
    fn what_something_else_needs_is_refused() {
        let why = |text: &str| Shortcut::of(text).refusal(&[Shortcut::open()]).expect(text);
        for (text, what) in TAKEN {
            assert!(why(text).ends_with(&format!("is used by macOS for {what}.")), "{text}");
        }
        assert_eq!(why("cmd+space"), "⌘Space is used by macOS for Spotlight.");
        assert!(why("control+escape").contains("Esc twice"));
        assert!(why("k").contains("normal typing") && why("shift+k").contains("normal typing"));
        assert!(why("shift+cmd+space").contains("already a Freefall shortcut"));
        for fine in ["f13", "option+cmd+k", "control+option+cmd+.", "control+shift+space"] {
            assert_eq!(Shortcut::of(fine).refusal(&[Shortcut::open()]), None);
        }
        assert_eq!(Shortcut::open().refusal(&[]), None);
    }
}
