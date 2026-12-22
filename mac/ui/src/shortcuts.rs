//! The shortcuts that work in every app, and what is wrong with them.

use freefall_app::{Modifier, Settings, Shortcut};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Held for as long as the user talks.
    Talk,
    /// Opens the box, and closes it.
    Open,
    Stop,
}

/// What this Mac does with the keys.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Keyboard {
    /// What macOS changes the language of the keyboard with.
    pub changes: Vec<Shortcut>,
    /// What macOS did not give us: another app has it.
    pub taken: Vec<Shortcut>,
}

impl Key {
    pub const ALL: [Key; 3] = [Key::Talk, Key::Open, Key::Stop];

    /// `None`: the user wants none.
    pub fn shortcut(self, settings: &Settings, keyboard: &Keyboard) -> Option<Shortcut> {
        match self {
            Key::Talk => Some(settings.talk_shortcut(&keyboard.changes)),
            Key::Open => settings.open.clone(),
            Key::Stop => settings.stop.clone(),
        }
    }

    pub fn set(self, shortcut: Option<Shortcut>, settings: &mut Settings) {
        let place = match self {
            Key::Talk => &mut settings.talk,
            Key::Open => &mut settings.open,
            Key::Stop => &mut settings.stop,
        };
        *place = shortcut;
    }
}

impl Keyboard {
    /// Why it does not work, or does something else too.
    pub fn trouble(&self, shortcut: &Shortcut) -> Option<String> {
        if self.taken.contains(shortcut) {
            Some(format!("Another app uses {shortcut}. Pick another shortcut."))
        } else if self.changes.contains(shortcut) {
            let another = Shortcut::talk_elsewhere();
            Some(format!(
                "{shortcut} also switches the keyboard on this Mac. Pick another shortcut, for example {another}."
            ))
        } else {
            None
        }
    }
}

/// The ones to have now. None while the user presses the keys for another.
pub fn wanted(settings: &Settings, keyboard: &Keyboard, recording: Option<Key>) -> Vec<(Key, Shortcut)> {
    let ours = |key: Key| Some((key, key.shortcut(settings, keyboard)?));
    let all = Key::ALL.into_iter().filter(|_| recording.is_none());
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
    fn who_did_not_choose_one_gets_one_that_works() {
        let settings = Settings::default();
        let here = Keyboard {
            changes: vec![Shortcut::talk()],
            taken: vec![],
        };
        assert_eq!(
            Key::Talk.shortcut(&settings, &Keyboard::default()),
            Some(Shortcut::talk())
        );
        let other = Key::Talk.shortcut(&settings, &here).unwrap();
        assert_eq!(
            (other.clone(), here.trouble(&other)),
            (Shortcut::talk_elsewhere(), None)
        );
        assert_eq!(Key::Open.shortcut(&settings, &here), Some(Shortcut::open()));
        assert_eq!(Key::Stop.shortcut(&settings, &here), None);
    }

    #[test]
    fn what_is_wrong_with_a_shortcut_is_told() {
        let keyboard = Keyboard {
            changes: vec![Shortcut::talk()],
            taken: vec![Shortcut::open()],
        };
        assert_eq!(
            keyboard.trouble(&Shortcut::talk()).unwrap(),
            "⌃Space also switches the keyboard on this Mac. Pick another shortcut, for example ⌃⇧Space."
        );
        assert_eq!(
            keyboard.trouble(&Shortcut::open()).unwrap(),
            "Another app uses ⇧⌘Space. Pick another shortcut."
        );
    }

    #[test]
    fn our_keys_are_everywhere_but_not_while_they_choose_others() {
        let mut settings = Settings::default();
        let keyboard = Keyboard::default();
        assert_eq!(
            wanted(&settings, &keyboard, None),
            [(Key::Talk, Shortcut::talk()), (Key::Open, Shortcut::open())]
        );
        assert_eq!(wanted(&settings, &keyboard, Some(Key::Stop)), []);
        settings.open = None;
        assert_eq!(wanted(&settings, &keyboard, None), [(Key::Talk, Shortcut::talk())]);
    }

    #[test]
    fn keys_are_known_by_their_bits() {
        let shortcut: Shortcut = "control+option+shift+cmd+space".parse().unwrap();
        // With Caps Lock, and what macOS keeps for itself.
        assert_eq!(from_flags(49, 0x1F_0120), shortcut);
        assert_eq!(from_flags(49, 0x4_0000), Shortcut::talk());
        assert_eq!(for_carbon(&shortcut), 0x1B00);
        assert_eq!(for_carbon(&Shortcut::open()), 0x300);
    }
}
