//! Keys that are never sent together.

use std::collections::BTreeSet;

use freefall_lines::keys::{Key, is_media, is_modifier, unside};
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

/// Whether the plan writes something or runs a shortcut in the app that the agent
/// sees in front. What only the Mac hears is for no app. And what closes or
/// quits is for the one that really is in front: the user may mean a window that
/// the agent does not see.
pub fn is_for_the_app_seen(plan: &[Event], held: &Held) -> bool {
    let mut held = held.clone();
    let mut is_for_it = false;
    for event in plan {
        held.note(&event.input, To::Nowhere);
        match event.input {
            Input::Text(_) => is_for_it = true,
            // Nothing happens yet. The next line may say which keys come to it.
            Input::KeyDown(key) if !is_modifier(key) => {
                let down = names(held.keys());
                if closes(&down) {
                    return false;
                }
                is_for_it |= !is_for_the_mac(&down);
            }
            _ => {}
        }
    }
    is_for_it
}

fn has_shortcut(flags: u64) -> bool {
    flags & flags_of(["cmd", "control"]) != 0
}

/// The keys that are down, whichever side they are on.
type Down = BTreeSet<Key>;

fn names(down: impl Iterator<Item = Key>) -> Down {
    down.map(unside).filter(|key| *key != "fn").collect()
}

fn holds(down: &Down, chord: &[Key]) -> bool {
    chord.iter().all(|key| down.contains(key))
}

fn is_for_the_mac(down: &Down) -> bool {
    let is_down = |chord: &&[Key]| chord.len() == down.len() && holds(down, chord);
    SYSTEM_CHORDS.iter().any(is_down) || down.iter().any(|key| is_media(key))
}

/// A tab, a window or the whole app, whatever else is down.
fn closes(down: &Down) -> bool {
    [["cmd", "w"], ["cmd", "q"]].iter().any(|chord| holds(down, chord))
}

fn refuse(down: impl Iterator<Item = Key>, one_app: bool) -> Result<(), Refusal> {
    let down = names(down);
    if SESSION_CHORDS.iter().any(|chord| holds(&down, chord)) {
        return Err(Refusal::saying(NotDone::BadCommand, SESSION));
    }
    if one_app && is_for_the_mac(&down) {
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
    fn only_what_writes_or_runs_a_shortcut_is_for_the_app_that_the_agent_sees() {
        let is_for_it = |action: Action, held: &[Key]| {
            let held = holding(held);
            is_for_the_app_seen(&plan(&action, &held, Point::default()), &held)
        };
        for keys in ["return", "escape", "cmd+t", "cmd+shift+t", "w", "shift+q", "ctrl+w"] {
            assert!(is_for_it(press(keys), &[]), "{keys}");
        }
        assert!(is_for_it(Action::Type("hi".into()), &[]));
        assert!(is_for_it(Action::Hold("a"), &[]));
        assert!(is_for_it(press("t"), &["cmd"]));
        for keys in ["cmd+space", "cmd+tab", "cmd+shift+4", "volumeup", "ctrl+f2", "shift"] {
            assert!(!is_for_it(press(keys), &[]), "the Mac hears {keys}, or nobody");
        }
        for keys in [
            "cmd+w",
            "cmd+q",
            "cmd+option+w",
            "cmd+shift+w",
            "rightcmd+q",
            "fn+cmd+w",
        ] {
            assert!(!is_for_it(press(keys), &[]), "{keys} closes what is there");
        }
        assert!(!is_for_it(press("w"), &["cmd"]), "it was held by an earlier line");
        assert!(!is_for_it(Action::Hold("q"), &["rightcmd"]));
        let at = Point::default();
        for action in [Action::Hold("cmd"), Action::Release("a"), Action::Move(at)] {
            assert!(!is_for_it(action, &["a"]));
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
