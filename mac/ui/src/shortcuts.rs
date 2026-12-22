//! The shortcuts that work in every app, and what is wrong with them.

use freefall_app::{Modifier, Settings, Shortcut, TalkKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Held for as long as the user talks.
    Talk,
    /// Opens the box, and closes it.
    Open,
    Stop,
}

const DICTATES: &str = "macOS starts its own dictation with Control twice. Pick other keys, or turn that off in System \
                        Settings > Keyboard.";

/// What this Mac does with the keys.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Keyboard {
    /// macOS itself begins to dictate with Control twice.
    pub dictates: bool,
    /// What macOS did not give us: another app has it.
    pub taken: Vec<Shortcut>,
}

impl Key {
    pub const ALL: [Key; 3] = [Key::Talk, Key::Open, Key::Stop];

    /// `None`: the user wants none, or talks with Control twice.
    pub fn shortcut(self, settings: &Settings) -> Option<Shortcut> {
        match self {
            Key::Talk => settings.talk.clone(),
            Key::Open => settings.open.clone(),
            Key::Stop => settings.stop.clone(),
        }
    }
}

impl Keyboard {
    /// Why it does not work, or does something else too.
    pub fn trouble(&self, key: &TalkKey) -> Option<String> {
        match key {
            TalkKey::ControlTwice if self.dictates => Some(DICTATES.into()),
            TalkKey::Keys(keys) if self.taken.contains(keys) => {
                Some(format!("Another app uses {keys}. Pick other keys."))
            }
            TalkKey::ControlTwice | TalkKey::Keys(_) => None,
        }
    }
}

/// The ones to have now. None while the user presses others to talk with.
pub fn wanted(settings: &Settings, is_recording: bool) -> Vec<(Key, Shortcut)> {
    let ours = |key: Key| Some((key, key.shortcut(settings)?));
    let all = Key::ALL.into_iter().filter(|_| !is_recording);
    all.filter_map(ours).collect()
}

/// The bits of each: of Cocoa and the settings of macOS, and of Carbon.
const BITS: [(Modifier, u64, u32); 4] = [
    (Modifier::Control, 0x4_0000, 0x1000),
    (Modifier::Option, 0x8_0000, 0x800),
    (Modifier::Shift, 0x2_0000, 0x200),
    (Modifier::Command, 0x10_0000, 0x100),
];

pub fn from_flags(code: u16, flags: u64) -> Shortcut {
    let held = BITS.iter().filter(|(_, bit, _)| flags & bit != 0);
    let modifiers = held.map(|(modifier, _, _)| *modifier).collect();
    Shortcut { code, modifiers }
}

pub fn for_carbon(shortcut: &Shortcut) -> u32 {
    let held = BITS
        .iter()
        .filter(|(modifier, _, _)| shortcut.modifiers.contains(modifier));
    held.map(|(_, _, bit)| bit).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_wrong_with_a_shortcut_is_told() {
        let theirs = TalkKey::Keys(Shortcut::open());
        let nothing = Keyboard::default();
        assert_eq!(
            nothing.trouble(&TalkKey::ControlTwice).or(nothing.trouble(&theirs)),
            None
        );
        let keyboard = Keyboard {
            dictates: true,
            taken: vec![Shortcut::open()],
        };
        assert_eq!(keyboard.trouble(&TalkKey::ControlTwice).as_deref(), Some(DICTATES));
        let why = keyboard.trouble(&theirs);
        assert_eq!(why.as_deref(), Some("Another app uses ⇧⌘Space. Pick other keys."));
        let another = TalkKey::Keys("option+cmd+k".parse().unwrap());
        assert_eq!(keyboard.trouble(&another), None);
    }

    #[test]
    fn our_keys_are_everywhere_but_not_while_they_choose_others() {
        let mut settings = Settings::default();
        assert_eq!(
            wanted(&settings, false),
            [(Key::Open, Shortcut::open())],
            "macOS has no shortcut of one key twice"
        );
        let talk: Shortcut = "option+cmd+k".parse().unwrap();
        settings.talk = Some(talk.clone());
        assert_eq!(
            wanted(&settings, false),
            [(Key::Talk, talk.clone()), (Key::Open, Shortcut::open())]
        );
        assert_eq!(wanted(&settings, true), []);
        settings.open = None;
        assert_eq!(wanted(&settings, false), [(Key::Talk, talk)]);
    }

    #[test]
    fn keys_are_known_by_their_bits() {
        let shortcut: Shortcut = "control+option+shift+cmd+space".parse().unwrap();
        // With Caps Lock, and what macOS keeps for itself.
        assert_eq!(from_flags(49, 0x1F_0120), shortcut);
        assert_eq!(from_flags(49, 0x12_0000), Shortcut::open());
        assert_eq!(for_carbon(&shortcut), 0x1B00);
        assert_eq!(for_carbon(&Shortcut::open()), 0x300);
    }
}
