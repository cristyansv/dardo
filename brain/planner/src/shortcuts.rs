//! Shortcuts the system handles, not the app in front.
//!
//! In Background mode, and in Drive with one shared app, keys go to one app's
//! process. A system-wide shortcut there does nothing or, worse, reaches
//! another app, so it is refused with a hint about what to do instead.

use std::collections::BTreeSet;

use freefall_lines::Command;
use freefall_protocol::brain::Platform;

/// Chords of the macOS login window, which acts on them even when they are
/// posted to one app's process (control+cmd+q sent to a single pid locks the
/// screen): lock, log out, force quit, sleep, restart, shut down.
const MACOS_SESSION: &[&str] = &[
    "control cmd q",
    "cmd shift q",
    "cmd option shift q",
    "cmd option escape",
    "cmd option shift escape",
];
/// Spotlight, the app switcher, the Dock, VoiceOver, the keyboard focus keys.
const MACOS_GLOBAL: &[&str] = &[
    "cmd space",
    "cmd option space",
    "cmd tab",
    "cmd shift tab",
    "cmd option d",
    "cmd f5",
    "cmd option f5",
    "control f2",
    "control f3",
    "control f8",
];
/// They save or copy the whole screen, not only the shared app.
const MACOS_SCREENSHOT: &[&str] = &[
    "cmd shift 3",
    "cmd shift 4",
    "cmd shift 5",
    "cmd shift 3 control",
    "cmd shift 4 control",
    "cmd shift 5 control",
];
// Win and Super are `cmd`, Alt is `option`. Ctrl+Space is left out: in an
// editor it is the app's own completion shortcut.
const WINDOWS_GLOBAL: &[&str] = &[
    "cmd",
    "cmd s",
    "cmd r",
    "cmd tab",
    "control escape",
    "option tab",
    "option shift tab",
];
const LINUX_GLOBAL: &[&str] = &[
    "cmd",
    "cmd space",
    "cmd tab",
    "option tab",
    "option shift tab",
    "option f2",
];

/// True for a `press` of a system-wide shortcut, such as cmd+space on macOS
/// or alt+tab on Windows.
pub fn is_global(cmd: &Command, platform: Platform) -> bool {
    match platform {
        Platform::Macos => presses(cmd, MACOS_GLOBAL) || presses(cmd, MACOS_SESSION),
        Platform::Windows => presses(cmd, WINDOWS_GLOBAL),
        Platform::Linux => presses(cmd, LINUX_GLOBAL),
    }
}

/// True for a `press` that captures the screen.
pub fn is_screenshot(cmd: &Command, platform: Platform) -> bool {
    platform == Platform::Macos && presses(cmd, MACOS_SCREENSHOT)
}

fn presses(cmd: &Command, chords: &[&str]) -> bool {
    if cmd.verb != "press" {
        return false;
    }
    // Right-hand modifiers count as left; fn and globe do not count.
    let keys: BTreeSet<&str> = cmd
        .keys()
        .map(|k| k.strip_prefix("right").filter(|rest| !rest.is_empty()).unwrap_or(k))
        .filter(|k| !matches!(*k, "fn" | "globe"))
        .collect();
    chords
        .iter()
        .any(|chord| chord.split(' ').collect::<BTreeSet<_>>() == keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::line;

    #[test]
    fn global_shortcuts_per_platform() {
        for (text, platform, global) in [
            ("press cmd+space", Platform::Macos, true),
            ("press rightcmd+tab", Platform::Macos, true),
            ("press control+cmd+q", Platform::Macos, true),
            ("press fn+cmd+space", Platform::Macos, true),
            ("press cmd+l", Platform::Macos, false),
            ("press right", Platform::Macos, false),
            ("press win", Platform::Windows, true),
            ("press alt+tab", Platform::Windows, true),
            ("press ctrl+space", Platform::Windows, false),
            ("press alt+f2", Platform::Linux, true),
            ("press cmd+space", Platform::Windows, false),
            ("type \"cmd+space\"", Platform::Macos, false),
        ] {
            assert_eq!(is_global(&line(text), platform), global, "{text} on {platform:?}");
        }
    }

    #[test]
    fn screenshots_are_a_mac_shortcut() {
        assert!(is_screenshot(&line("press cmd+shift+4"), Platform::Macos));
        assert!(is_screenshot(&line("press cmd+shift+control+3"), Platform::Macos));
        assert!(!is_screenshot(&line("press cmd+shift+4"), Platform::Windows));
        assert!(!is_screenshot(&line("press cmd+4"), Platform::Macos));
    }
}
