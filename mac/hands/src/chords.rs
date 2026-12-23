//! Keys that are never sent together.

use std::collections::BTreeSet;

use freefall_lines::keys::{Key, is_media, unside};
use freefall_protocol::NotDone;

use crate::keys::flags_of;
use crate::order::Refusal;
use crate::plan::{Event, Held, Input, To};

const SESSION: &str = "system chord (lock, log out or Force Quit) is never sent";
const SYSTEM: &str = "system shortcut (app search, app switcher, screenshot, Dock, VoiceOver, a focus \
                      key, sound, brightness or music) is not sent while keys go only to the shared app";
const SHORTCUTS: &str = "text is not typed while cmd or control is held (it would run shortcuts); \
                         release them first";

/// These lock the Mac, log out or open Force Quit, also when they are sent to
/// one process only, and whatever else is down.
const SESSION_CHORDS: [&[Key]; 3] = [
    &["control", "cmd", "q"],
    &["cmd", "shift", "q"],
    &["cmd", "option", "escape"],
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
            Input::Text(_) if has_shortcut(event.flags) || has_shortcut(flags_of(held.keys())) => {
                return Err(Refusal::saying(NotDone::BadCommand, SHORTCUTS));
            }
            _ => {}
        }
    }
    Ok(())
}

fn has_shortcut(flags: u64) -> bool {
    flags & flags_of(["cmd", "control"]) != 0
}

fn refuse(down: impl Iterator<Item = Key>, one_app: bool) -> Result<(), Refusal> {
    let down: BTreeSet<&str> = down.map(unside).filter(|key| *key != "fn").collect();
    let holds = |chord: &&[Key]| chord.iter().all(|key| down.contains(key));
    if SESSION_CHORDS.iter().any(holds) {
        return Err(Refusal::saying(NotDone::BadCommand, SESSION));
    }
    let is_down = |chord: &&[Key]| chord.len() == down.len() && holds(chord);
    if one_app && (SYSTEM_CHORDS.iter().any(is_down) || down.iter().any(|key| is_media(key))) {
        return Err(Refusal::saying(NotDone::BadCommand, SYSTEM));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use freefall_lines::keys::combo;
    use freefall_system::Point;

    use super::*;
    use crate::order::Action;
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
        check(&plan, &held, one_app).map_err(|refused| {
            let is_it = |why: &&str| refused.error == format!("bad_command: {why}");
            let known = [SESSION, SYSTEM, SHORTCUTS].into_iter().find(is_it);
            known.unwrap_or_else(|| panic!("{refused:?}"))
        })
    }

    fn press(keys: &str) -> Action {
        Action::Press(combo(keys, false).expect(keys))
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
                assert_eq!(sent(press(keys), &[], whose), Err(SESSION), "{keys}");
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
            "volumeup",
            "option+brightnessdown",
        ] {
            assert_eq!(sent(press(keys), &[], APP), Err(SYSTEM), "{keys}");
            assert_eq!(sent(press(keys), &[], MAC), Ok(()), "{keys}");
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
            "cmd+shift+space",
            "ctrl+space",
            "f5",
        ] {
            assert_eq!(sent(press(keys), &[], APP), Ok(()), "{keys}");
        }
    }

    #[test]
    fn keys_held_by_earlier_lines_count() {
        let held = ["control", "cmd"];
        assert_eq!(sent(press("q"), &held, APP), Err(SESSION));
        assert_eq!(sent(Action::Hold("q"), &held, APP), Err(SESSION));
        assert_eq!(sent(press("q"), &["cmd"], APP), Ok(()));
        assert_eq!(
            sent(Action::Hold("cmd"), &["shift", "q"], APP),
            Err(SESSION),
            "in any order"
        );
    }

    /// The Mac knows a shortcut by its modifiers and the key that goes down,
    /// whatever else is down.
    #[test]
    fn another_key_that_is_held_lets_none_of_them_through() {
        for keys in ["ctrl+cmd+q", "cmd+shift+q", "cmd+option+escape"] {
            for whose in [APP, MAC] {
                assert_eq!(sent(press(keys), &["a"], whose), Err(SESSION), "{keys}");
            }
        }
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
            flags: flags_of(["cmd"]),
        }];
        assert!(check(&made, &Held::default(), APP).is_err(), "whatever made the event");
    }
}
