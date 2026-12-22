//! Keys that are never sent together.

use std::collections::BTreeSet;

use freefall_lines::keys::flags_for;

use crate::order::{Key, Refusal};
use crate::plan::{Event, Held, Input, To};

const SESSION: &str = "bad_command: system chord (lock, log out or Force Quit) is never sent";
const SYSTEM: &str = "bad_command: system shortcut (app search, app switcher, screenshot, Dock, VoiceOver or a \
                      focus key) is not sent while keys go only to the shared app";
const SHORTCUTS: &str = "bad_command: text is not typed while cmd or control is held (it would run shortcuts); \
                         release them first";

/// These lock the Mac, log out or open Force Quit, also when they are sent to
/// one process only.
const SESSION_CHORDS: [&[Key]; 5] = [
    &["control", "cmd", "q"],
    &["cmd", "shift", "q"],
    &["cmd", "option", "shift", "q"],
    &["cmd", "option", "escape"],
    &["cmd", "option", "shift", "escape"],
];

/// App search, the app switcher, screenshots, the Dock, VoiceOver, and the
/// keys that take the focus to the menu bar or the Dock.
const SYSTEM_CHORDS: [&[Key]; 16] = [
    &["cmd", "space"],
    &["cmd", "option", "space"],
    &["cmd", "tab"],
    &["cmd", "shift", "tab"],
    &["cmd", "option", "d"],
    &["cmd", "f5"],
    &["cmd", "option", "f5"],
    &["control", "f2"],
    &["control", "f3"],
    &["control", "f8"],
    &["cmd", "shift", "3"],
    &["cmd", "shift", "4"],
    &["cmd", "shift", "5"],
    &["cmd", "shift", "control", "3"],
    &["cmd", "shift", "control", "4"],
    &["cmd", "shift", "control", "5"],
];

/// Follows the keys through a plan before any of it is sent. `one_app`: they
/// are for one app only, and nothing of them may reach the Mac.
pub fn check(plan: &[Event], held: &Held, one_app: bool) -> Result<(), Refusal> {
    let mut held = held.clone();
    for event in plan {
        held.note(&event.input, To::Nowhere);
        match event.input {
            Input::KeyDown(_) => refuse(held.keys(), one_app)?,
            Input::Text(_) if has_shortcut(event.flags) || has_shortcut(flags_for(held.keys())) => {
                return Err(Refusal::new(SHORTCUTS));
            }
            _ => {}
        }
    }
    Ok(())
}

fn has_shortcut(flags: u64) -> bool {
    flags & flags_for(["cmd", "control"]) != 0
}

fn refuse(down: impl Iterator<Item = Key>, one_app: bool) -> Result<(), Refusal> {
    let down: BTreeSet<Key> = down
        .map(|key| key.strip_prefix("right").filter(|side| !side.is_empty()).unwrap_or(key))
        .filter(|key| *key != "fn")
        .collect();
    let is_one_of = |chords: &[&[Key]]| chords.iter().any(|chord| down == chord.iter().copied().collect());
    if is_one_of(&SESSION_CHORDS) {
        return Err(Refusal::new(SESSION));
    }
    if one_app && is_one_of(&SYSTEM_CHORDS) {
        return Err(Refusal::new(SYSTEM));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use freefall_lines::keys::parse_combo;
    use freefall_system::Point;

    use super::*;
    use crate::order::{Action, key};
    use crate::plan::plan;

    /// Whether the keys are for one app only.
    const APP: bool = true;
    const MAC: bool = false;

    fn holding(keys: &[Key]) -> Held {
        let mut held = Held::default();
        for key in keys {
            held.note(&Input::KeyDown(key), To::System);
        }
        held
    }

    fn sent(action: Action, held: &[Key], one_app: bool) -> Result<(), &'static str> {
        let held = holding(held);
        let plan = plan(&action, &held, Point::default());
        check(&plan, &held, one_app).map_err(|refused| match refused.error {
            std::borrow::Cow::Borrowed(error) => error,
            error => panic!("{error}"),
        })
    }

    fn combo(keys: &str) -> Action {
        let keys = parse_combo(keys, false).expect(keys);
        Action::Press(keys.iter().map(|name| key(name).unwrap()).collect())
    }

    #[test]
    fn locking_logging_out_and_force_quit_are_never_sent() {
        for keys in [
            "ctrl+cmd+q",
            "cmd+option+escape",
            "cmd+shift+q",
            "cmd+option+shift+q",
            "rightcmd+ctrl+q",
            "command+control+Q",
            "cmd+opt+esc",
            "fn+ctrl+cmd+q",
            "cmd+option+shift+escape",
        ] {
            for whose in [APP, MAC] {
                assert_eq!(sent(combo(keys), &[], whose), Err(SESSION), "{keys}");
            }
        }
    }

    #[test]
    fn system_shortcuts_stay_out_of_one_app() {
        for keys in [
            "cmd+space",
            "cmd+option+space",
            "cmd+tab",
            "cmd+shift+tab",
            "cmd+shift+3",
            "cmd+shift+4",
            "cmd+shift+5",
            "cmd+ctrl+shift+3",
            "ctrl+shift+cmd+4",
            "ctrl+shift+cmd+5",
            "cmd+option+d",
            "cmd+f5",
            "option+cmd+f5",
            "ctrl+f2",
            "ctrl+f3",
            "ctrl+f8",
            "fn+ctrl+f2",
            "rightcmd+space",
        ] {
            assert_eq!(sent(combo(keys), &[], APP), Err(SYSTEM), "{keys}");
            assert_eq!(sent(combo(keys), &[], MAC), Ok(()), "{keys}");
        }
    }

    #[test]
    fn ordinary_keys_go_through() {
        for keys in [
            "cmd+q",
            "cmd+w",
            "ctrl+q",
            "cmd+shift+t",
            "escape",
            "right",
            "cmd+right",
            "cmd+v",
            "cmd+shift+6",
            "ctrl+space",
            "f5",
        ] {
            assert_eq!(sent(combo(keys), &[], APP), Ok(()), "{keys}");
        }
    }

    #[test]
    fn keys_held_by_earlier_lines_count() {
        let held = ["control", "cmd"];
        assert_eq!(sent(combo("q"), &held, APP), Err(SESSION));
        assert_eq!(sent(Action::Hold("q"), &held, APP), Err(SESSION));
        assert_eq!(sent(combo("q"), &["cmd"], APP), Ok(()));
        assert_eq!(
            sent(Action::Hold("cmd"), &["shift", "q"], APP),
            Err(SESSION),
            "in any order"
        );
    }

    #[test]
    fn text_is_not_typed_as_shortcuts() {
        let text = || Action::Type("q".into());
        for held in [&["control", "cmd"][..], &["cmd"], &["rightcontrol"]] {
            for whose in [APP, MAC] {
                assert_eq!(sent(text(), held, whose), Err(SHORTCUTS), "{held:?}");
            }
        }
        assert_eq!(sent(text(), &["shift"], APP), Ok(()), "shift is only capitals");
        let made = [Event {
            input: Input::Text("q".into()),
            flags: flags_for(["cmd"]),
        }];
        assert!(check(&made, &Held::default(), APP).is_err(), "whatever made the event");
    }
}
