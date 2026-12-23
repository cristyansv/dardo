//! Lines that may not run as things are, whatever they do: the wrong mode, or
//! something this client cannot do.

use freefall_kernel::Platform;
use freefall_lines::{Command, Effect, Hold, Verb, quote};
use freefall_protocol::{Mode, NotDone};

use crate::settings::Settings;
use crate::shortcuts::{is_global, is_screenshot};

/// Windows Drive types one character per call with a pause: this many take
/// about 15 s, half of what the brain waits for a line.
const WINDOWS_DRIVE_CHARS: usize = 1_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// Why, in the list of what ran.
    pub why: String,
    /// What the model hears.
    pub advice: Option<String>,
    /// The rest of the turn was written as if the line ran: skip it too.
    pub ends_turn: bool,
}

impl Refusal {
    pub fn skipped(why: &str) -> Refusal {
        Refusal {
            why: format!("skipped: {why}"),
            advice: None,
            ends_turn: false,
        }
    }
}

/// A line that lets go of something runs also after one that did not.
pub fn lets_go(cmd: &Command, mouse_down: bool) -> bool {
    match cmd.verb {
        Verb::Release(Some(Hold::Mouse(_))) => mouse_down,
        Verb::Release(_) => true,
        _ => false,
    }
}

/// Why the mode or the platform does not take this line.
pub fn by_mode(cmd: &Command, settings: &Settings) -> Option<Refusal> {
    if settings.guide() {
        let shows = matches!(cmd.effect(), Effect::Shows | Effect::None);
        return (!shows).then(|| Refusal {
            why: "refused: guide mode never acts".into(),
            advice: Some(format!(
                "{} refused: Guide mode never acts. Point at it and let the user do it.",
                cmd.written
            )),
            ends_turn: false,
        });
    }
    let (why, reason) = one_app_only(cmd, settings).or_else(|| too_long(cmd, settings))?;
    Some(Refusal {
        why: format!("refused: {why}"),
        advice: Some(format!("{reason} The rest of that turn was skipped.")),
        ends_turn: true,
    })
}

fn one_app_only(cmd: &Command, settings: &Settings) -> Option<(&'static str, String)> {
    if !settings.keys_go_to_one_app() {
        return None;
    }
    let (platform, line) = (settings.platform, &cmd.written);
    if settings.mode == Mode::Background {
        let how = match platform {
            Platform::Macos => {
                "To work in another app write open \"App Name\": it stays behind the other windows. Only the user brings \
                 it to the front, or turns Background off in the menu of Freefall."
            }
            _ => "Work inside the app you are given, or click inside one of its windows.",
        };
        return is_global(cmd, platform).then(|| {
            (
                "background mode",
                format!(
                    "{line} refused: in Background mode keys reach only the app in front, so system shortcuts (app \
                     search, the app switcher) do nothing. {how}"
                ),
            )
        });
    }
    (is_global(cmd, platform) || is_screenshot(cmd, platform)).then(|| {
        (
            "private mode",
            format!(
                "{line} refused: in Private mode keys go only to the shared app, so system shortcuts (app search, the \
                 app switcher) and screenshots do nothing. Work inside the shared app."
            ),
        )
    })
}

fn too_long(cmd: &Command, settings: &Settings) -> Option<(&'static str, String)> {
    let Verb::Type(text) = &cmd.verb else { return None };
    let n = text.chars().count();
    let is_slow = settings.mode == Mode::Drive && settings.platform == Platform::Windows;
    (is_slow && n > WINDOWS_DRIVE_CHARS).then(|| {
        (
            "too long for one type line",
            format!(
                "type of {n} characters refused: Windows Drive types at most {WINDOWS_DRIVE_CHARS} characters in one \
                 type line. Nothing was typed. Split the text into type lines of at most {WINDOWS_DRIVE_CHARS} \
                 characters each."
            ),
        )
    })
}

/// A `hold mouse` before anything moved the pointer. A refused release has to
/// let go where the button went down, so that place must be known.
pub fn unplaced_press(cmd: &Command) -> Refusal {
    Refusal {
        why: "refused: hold mouse needs a move or click first".into(),
        advice: Some(format!(
            "{} refused: move the pointer to the start point first (move X Y), then hold mouse.",
            cmd.written
        )),
        ends_turn: true,
    }
}

/// A text for something that takes none: on a page every letter is a shortcut.
pub fn no_field() -> Refusal {
    Refusal {
        why: "refused: no field has the keys: click the field first (for a game without fields: press a)".into(),
        advice: Some(
            "Nothing was typed: no field had the keys, and there every letter is a shortcut. Click the field first, \
             then type. Only a game takes keys without a field: press them one by one there (press a)."
                .into(),
        ),
        ends_turn: true,
    }
}

/// A message to somebody whom the model has not seen there and nobody named.
pub fn for_a_stranger(line: &str, who: &str) -> Refusal {
    let what = format!("what has the keys is a message to {}, whom nobody named", quote(who));
    let then = "look which chat is open, and write there only if it is the right one";
    Refusal {
        why: format!("refused: {what}: {then}"),
        advice: Some(format!(
            "{line} refused, and nothing was written: {what}. Before you go on, {then}."
        )),
        ends_turn: true,
    }
}

/// They asked for less than that, and hear nothing of it.
pub fn unasked(line: &str, why: &str) -> Refusal {
    Refusal {
        why: format!("refused: {why}"),
        advice: Some(format!("{line} did not run: {why}.")),
        ends_turn: true,
    }
}

/// How the model can go on after the client refused a line and did not do it.
/// `None`: it cannot, and the run stops.
pub fn way_around(error: &str, mode: Mode) -> Option<&'static str> {
    let is_behind = matches!(mode, Mode::Background | Mode::DryRun);
    Some(match NotDone::of(error)? {
        NotDone::NoTargetApp if is_behind => {
            "no app is receiving input yet. Write open \"App name\" for the app you need, or click inside one of its \
             windows first; system-wide shortcuts such as Spotlight do not work here."
        }
        NotDone::OpenNotFound if lists_names(error) => {
            "no app or folder has that name on this computer. If one of the apps that are called nearly so is what the \
             task means, write open with its name as it stands there. Else do the job in an app that is already open."
        }
        NotDone::OpenNotFound => {
            "no app or folder has that name on this computer. Use the exact app name, or do the job in an app that is \
             already open."
        }
        NotDone::NoTab => {
            "no tab and no window has that name. If one of those that are there is what the task means, write tab with \
             its name as it stands there. Else open the app or the page."
        }
        NotDone::OffTargetApp => {
            "this session is limited to one app, so another app or a folder cannot be opened. Do the task inside the \
             shared app, or tell the user with say what you need them to share."
        }
        NotDone::ElementDisabled => {
            "that element is disabled right now. Look at the screenshot for what must happen first."
        }
        NotDone::OffTargetElement => {
            "that element is not in the app you are working in. Use the elements listed this turn."
        }
        NotDone::OffTargetWindow => {
            "nothing was pressed: that place is outside the windows of the shared app, or another window covers it. Use \
             an element listed this turn, or a place that you can see."
        }
        NotDone::BackgroundFocus => {
            "focusing that element would bring its app to the front, which Background mode never does. To write into it, \
             type #N \"text\" is enough: it needs no focus. If something else needs it, tell the user with say what they \
             have to do."
        }
        NotDone::NotInBackground => {
            "that does not reach an app in the background, and nothing was done. Use another element listed this turn \
             (press #N, type #N \"text\"), or tell the user with say what they have to do."
        }
        NotDone::NoEcho => "the text did go out, maybe to something else: look before you type it once more.",
        _ => return None,
    })
}

/// When no app or tab has the name, the client may say which are there, for a
/// model to choose from.
pub fn lists_names(error: &str) -> bool {
    error.contains('"')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{line, settings};

    #[test]
    fn each_mode_refuses_what_it_cannot_do() {
        let refused = |text: &str, mode, private, platform| {
            by_mode(
                &line(text),
                &Settings {
                    mode,
                    private,
                    platform,
                    ..settings()
                },
            )
        };
        let long = format!("type \"{}\"", "x".repeat(1_001));
        for (text, mode, private, platform, why, ends_turn) in [
            ("click 1 1", Mode::Guide, false, Platform::Macos, "guide mode", false),
            (
                "press cmd+space",
                Mode::Background,
                false,
                Platform::Macos,
                "background mode",
                true,
            ),
            (
                "press alt+tab",
                Mode::Background,
                false,
                Platform::Windows,
                "background mode",
                true,
            ),
            (
                "press cmd+shift+4",
                Mode::Drive,
                true,
                Platform::Macos,
                "private mode",
                true,
            ),
            (long.as_str(), Mode::Drive, false, Platform::Windows, "too long", true),
        ] {
            let refusal = refused(text, mode, private, platform).unwrap();
            assert!(
                refusal.why.contains(why) && refusal.ends_turn == ends_turn,
                "{refusal:?}"
            );
        }
        for (text, mode, private, platform) in [
            ("say \"hi\"", Mode::Guide, false, Platform::Macos),
            ("press cmd+space", Mode::Drive, false, Platform::Macos),
            ("press cmd+l", Mode::Background, true, Platform::Macos),
            ("press cmd+shift+4", Mode::Background, false, Platform::Macos),
            (long.as_str(), Mode::Background, false, Platform::Windows),
            (long.as_str(), Mode::Drive, false, Platform::Macos),
        ] {
            assert_eq!(refused(text, mode, private, platform), None, "{mode:?}");
        }
    }

    #[test]
    fn only_a_refusal_that_did_nothing_has_a_way_around() {
        for (error, advice) in [
            ("open_not_found", "exact app name"),
            (
                "open_not_found: but this computer has \"Paint 2026\"",
                "as it stands there",
            ),
            ("not_in_background: no shortcuts", "press #N"),
            ("background_focus: it would come to the front", "type #N"),
        ] {
            let told = way_around(error, Mode::Background).unwrap();
            assert!(told.contains(advice), "{told}");
            // Who refuses these has no other mode that acts.
            assert!(!told.contains("Drive"), "{told}");
        }
        for error in [
            "off_target_window: a gap",
            "no_echo: Return was not pressed",
            "no_tab: Mail: \"Inbox\"",
        ] {
            assert!(way_around(error, Mode::Drive).is_some(), "{error}");
        }
        for (error, mode) in [
            ("no acknowledgement", Mode::Background),
            ("target_changed: it left the front while typing", Mode::Drive),
            // There it is the app the user chose, and it is gone.
            ("no_target_app", Mode::Drive),
        ] {
            assert_eq!(way_around(error, mode), None, "{error}");
        }
    }
}
