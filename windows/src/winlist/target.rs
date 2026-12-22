//! Which app `--private NAME` means. Some are never shared, because their
//! windows hold what belongs to other programs.

use freefall_console::privacy::{TargetBinding, WindowInfo};

use super::{FRAME_HOST_CLASS, FRAME_HOST_IMAGE, RawWindow, owner, window_infos};

/// The executable that hosts console programs on Windows 11.
const TERMINAL: &str = "WindowsTerminal";

/// The most windows a no-match report lists.
const MAX_CONSIDERED: usize = 40;

/// The most characters of a window title a no-match report shows.
const MAX_TITLE: usize = 60;

/// `--private NAME`: the executable's file stem, case-insensitive
/// (`notepad`, `Notepad.exe` and a full path all match notepad.exe).
pub fn exe_matches(image_path: &str, name: &str) -> bool {
    let file = image_path.rsplit(['\\', '/']).next().unwrap_or(image_path);
    let stem = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))
        .unwrap_or(file);
    let want = name.rsplit(['\\', '/']).next().unwrap_or(name);
    let want = want
        .strip_suffix(".exe")
        .or_else(|| want.strip_suffix(".EXE"))
        .unwrap_or(want);
    !want.is_empty() && stem.eq_ignore_ascii_case(want)
}

/// Pick the app instance for `--private NAME`: the process of the topmost
/// visible window whose executable matches. `image` answers the image path
/// of a pid (QueryFullProcessImageNameW).
pub fn find_target(
    windows: &[(isize, WindowInfo)],
    name: &str,
    image: &dyn Fn(u32) -> Option<String>,
) -> Result<TargetBinding, String> {
    if let Some(refused) = refusal(name) {
        return Err(refused);
    }
    windows
        .iter()
        .filter(|(_, w)| w.on_screen)
        .find(|(_, w)| image(w.owner.pid).is_some_and(|p| exe_matches(&p, name)))
        .map(|(_, w)| w.owner)
        .ok_or_else(|| {
            let missing = format!("no visible window of an app named {name:?}; start it first");
            // Windows Terminal draws cmd, PowerShell and every other console
            // program it hosts, so those have no window of their own and
            // `--private cmd` finds nothing. Binding Windows Terminal instead
            // would share every Terminal window and every tab, other programs'
            // included, so Private mode never does that and the hint does not
            // suggest it.
            let terminal = windows
                .iter()
                .any(|(_, w)| w.on_screen && image(w.owner.pid).is_some_and(|p| exe_matches(&p, TERMINAL)));
            if terminal && !exe_matches(name, TERMINAL) {
                let stem = name.rsplit(['\\', '/']).next().unwrap_or(name);
                format!(
                    "{missing}. If it runs in Windows Terminal, Private mode cannot share it: Windows \
                     Terminal shows it inside a window whose tabs can hold other programs. Start it in \
                     a console window of its own (conhost.exe {stem}) and try again"
                )
            } else {
                missing
            }
        })
}

/// Names Private mode never binds, whatever is on screen: each one draws
/// windows that belong to other programs.
fn refusal(name: &str) -> Option<String> {
    // Windows Terminal holds many tabs, each running its own program, so
    // binding it could show or type into the wrong tab.
    if exe_matches(name, TERMINAL) {
        return Some(
            "Private mode cannot share Windows Terminal: its tabs can hold other programs, so \
             the agent could see or type into the wrong one. Start the shell in a console window \
             of its own (for example conhost.exe powershell) and name the shell instead (--private \
             powershell)"
                .to_string(),
        );
    }
    // ApplicationFrameHost draws the frame of every Store app. A frame whose
    // app cannot be read (suspended, starting) stays with it, so binding it
    // could share another Store app's window.
    if exe_matches(name, FRAME_HOST_IMAGE) {
        return Some(
            "Private mode cannot share ApplicationFrameHost: it draws the frame of every Store \
             app, so the agent could see another app. Name the Store app itself instead (for \
             example Notepad or CalculatorApp)"
                .to_string(),
        );
    }
    None
}

/// [`find_target`] over the raw window list. When no window matches, the
/// error lists the visible top-level windows that were considered (title,
/// process file name, and why each does not count), so a user can report
/// what Freefall saw. `title` reads a window's title
/// (GetWindowTextW); it is only called on that failure path.
pub fn find_target_in(
    raws: &[RawWindow],
    name: &str,
    start_time: &dyn Fn(u32) -> Option<u64>,
    image: &dyn Fn(u32) -> Option<String>,
    title: &dyn Fn(isize) -> String,
) -> Result<TargetBinding, String> {
    if let Some(refused) = refusal(name) {
        return Err(refused);
    }
    find_target(&window_infos(raws, start_time), name, image).map_err(|missing| {
        let lines = considered(raws, start_time, image, title);
        if lines.is_empty() {
            return format!("{missing}. No visible window was found at all");
        }
        format!(
            "{missing}. Windows considered (titles can name your files; edit them before sharing \
             this):\n{}",
            lines.join("\n")
        )
    })
}

/// One line per visible top-level window, topmost first: title, process
/// file name (never the folder), pid, and why it counts or not.
fn considered(
    raws: &[RawWindow],
    start_time: &dyn Fn(u32) -> Option<u64>,
    image: &dyn Fn(u32) -> Option<String>,
    title: &dyn Fn(isize) -> String,
) -> Vec<String> {
    let visible: Vec<&RawWindow> = raws.iter().filter(|w| w.visible).collect();
    let mut lines: Vec<String> = visible
        .iter()
        .take(MAX_CONSIDERED)
        .map(|w| {
            let (pid, _) = owner(w);
            let path = image(pid);
            let file = path
                .as_deref()
                .map(|p| p.rsplit(['\\', '/']).next().unwrap_or(p).to_string())
                .unwrap_or_else(|| "(process not readable)".to_string());
            let state = if start_time(pid).is_none() {
                "process not readable, so never matched"
            } else if w.class == FRAME_HOST_CLASS && w.frame_host && pid == w.pid {
                "Store app frame whose app was not found (suspended or starting)"
            } else if w.cloaked {
                "cloaked (another desktop, or a suspended Store app)"
            } else if w.iconic {
                "minimized"
            } else if !w.on_screen() {
                "zero size"
            } else {
                "on screen"
            };
            let t = title(w.hwnd);
            let mut shown: String = t.chars().take(MAX_TITLE).collect();
            if t.chars().count() > MAX_TITLE {
                shown.push('…');
            }
            format!("  {shown:?} {file} (pid {pid}): {state}")
        })
        .collect();
    if visible.len() > MAX_CONSIDERED {
        lines.push(format!("  … and {} more", visible.len() - MAX_CONSIDERED));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::winlist::tests::raw;
    use crate::winlist::{CORE_WINDOW_CLASS, paint_order};

    /// A desktop with Store Notepad and Store Calculator,
    /// both drawn in frames that belong to ApplicationFrameHost (pid 500),
    /// a frame whose app is suspended, and a program that registers the
    /// frame's class name to pass for a Store app.
    fn store_desktop() -> Vec<RawWindow> {
        let frame = |hwnd, hosted: Vec<(String, u32, isize)>| RawWindow {
            class: FRAME_HOST_CLASS.into(),
            frame_host: true,
            hosted,
            ..raw(hwnd, 500, [0, 0, 400, 300])
        };
        let title_bar = ("ApplicationFrameTitleBarWindow".to_string(), 500, 90);
        vec![
            frame(1, vec![title_bar.clone(), (CORE_WINDOW_CLASS.into(), 42, 11)]),
            frame(2, vec![title_bar.clone(), (CORE_WINDOW_CLASS.into(), 43, 12)]),
            frame(3, vec![title_bar]),
            RawWindow {
                class: FRAME_HOST_CLASS.into(),
                hosted: vec![(CORE_WINDOW_CLASS.into(), 42, 11)],
                ..raw(4, 600, [0, 0, 400, 300])
            },
        ]
    }

    fn store_image(pid: u32) -> Option<String> {
        Some(
            match pid {
                500 => r"C:\Windows\System32\ApplicationFrameHost.exe",
                42 => r"C:\Program Files\WindowsApps\Microsoft.WindowsNotepad_8wekyb3d8bbwe\Notepad\Notepad.exe",
                43 => r"C:\Program Files\WindowsApps\Microsoft.WindowsCalculator_8wekyb3d8bbwe\CalculatorApp.exe",
                600 => r"C:\Tools\lookalike.exe",
                _ => return None,
            }
            .to_string(),
        )
    }

    #[test]
    fn store_notepad_is_found_through_the_frame_host_and_shares_only_its_frame() {
        let raws = store_desktop();
        let start = |pid: u32| Some(pid as u64 * 10);
        let notitle = |_| String::new();
        let notepad = find_target_in(&raws, "Notepad", &start, &store_image, &notitle).unwrap();
        assert_eq!(
            notepad,
            TargetBinding {
                pid: 42,
                start_time: 420
            },
            "the app, not the frame host"
        );
        // What Private mode captures: Notepad's frame only. Calculator's
        // frame, the suspended frame and the look-alike all belong to other
        // processes, although the look-alike hosts a CoreWindow of pid 42.
        let list = window_infos(&raws, &start);
        let shared: Vec<isize> = paint_order(&list, notepad).iter().map(|(h, _)| *h).collect();
        assert_eq!(shared, vec![1]);
        let calculator = find_target_in(&raws, "calculatorapp.exe", &start, &store_image, &notitle).unwrap();
        assert_eq!(calculator.pid, 43);
        let shared: Vec<isize> = paint_order(&list, calculator).iter().map(|(h, _)| *h).collect();
        assert_eq!(shared, vec![2]);
    }

    #[test]
    fn the_frame_host_itself_is_never_bound() {
        // Binding ApplicationFrameHost would share every frame it still
        // owns, such as another Store app's suspended or starting frame
        // (here window 3). Refused in any spelling, on screen or not.
        let raws = store_desktop();
        let start = |pid: u32| Some(pid as u64);
        for name in [
            "ApplicationFrameHost",
            "applicationframehost.EXE",
            r"C:\Windows\System32\ApplicationFrameHost.exe",
        ] {
            let e = find_target_in(&raws, name, &start, &store_image, &|_| String::new()).unwrap_err();
            assert!(e.contains("cannot share ApplicationFrameHost"), "{name}: {e}");
            assert!(!e.contains("Windows considered"), "a refusal lists nothing: {e}");
            let e = find_target(&window_infos(&raws, &start), name, &store_image).unwrap_err();
            assert!(e.contains("cannot share ApplicationFrameHost"), "{name}: {e}");
        }
    }

    #[test]
    fn no_match_lists_the_windows_considered() {
        let mut minimized = raw(5, 42, [0, 0, 400, 300]);
        minimized.iconic = true;
        let mut elsewhere = raw(6, 43, [0, 0, 400, 300]);
        elsewhere.cloaked = true;
        let mut hidden = raw(7, 44, [0, 0, 400, 300]);
        hidden.visible = false;
        let mut raws = store_desktop();
        raws.extend([minimized, elsewhere, hidden, raw(8, 77, [0, 0, 400, 300])]);
        // pid 77 (an elevated app, say) cannot be opened.
        let start = |pid: u32| (pid != 77).then_some(pid as u64);
        let title = |h: isize| match h {
            1 => "Untitled - Notepad".to_string(),
            5 => "notes.txt - Notepad".to_string(),
            8 => "x".repeat(100),
            _ => format!("window {h}"),
        };
        let e = find_target_in(&raws, "Word", &start, &store_image, &title).unwrap_err();
        assert!(
            e.starts_with("no visible window of an app named \"Word\"; start it first."),
            "{e}"
        );
        for line in [
            "  \"Untitled - Notepad\" Notepad.exe (pid 42): on screen",
            "  \"window 2\" CalculatorApp.exe (pid 43): on screen",
            "  \"window 3\" ApplicationFrameHost.exe (pid 500): Store app frame whose app was not found",
            "  \"window 4\" lookalike.exe (pid 600): on screen",
            "  \"notes.txt - Notepad\" Notepad.exe (pid 42): minimized",
            "  \"window 6\" CalculatorApp.exe (pid 43): cloaked",
        ] {
            assert!(e.contains(line), "missing {line:?} in:\n{e}");
        }
        assert!(!e.contains("window 7"), "hidden windows are not listed: {e}");
        assert!(
            e.contains(&format!(
                "  \"{}…\" (process not readable) (pid 77): process not readable",
                "x".repeat(60)
            )),
            "{e}"
        );
        assert!(!e.contains("WindowsApps"), "file names only, never folders: {e}");
        // Long lists are cut.
        let many: Vec<RawWindow> = (1..=50).map(|h| raw(h, 9, [0, 0, 1, 1])).collect();
        let e = find_target_in(&many, "Word", &start, &|_| None, &|_| String::new()).unwrap_err();
        assert_eq!(e.lines().count(), 1 + MAX_CONSIDERED + 1, "{e}");
        assert!(e.ends_with("  … and 10 more"), "{e}");
        let e = find_target_in(&[], "Word", &start, &store_image, &title).unwrap_err();
        assert!(e.ends_with("No visible window was found at all"), "{e}");
    }

    #[test]
    fn finds_the_target_by_executable_name() {
        assert!(exe_matches(r"C:\Windows\System32\notepad.exe", "Notepad"));
        assert!(exe_matches(r"C:\x\freefall-fixture.exe", "freefall-fixture.exe"));
        assert!(!exe_matches(r"C:\x\notepad++.exe", "notepad"));
        assert!(!exe_matches(r"C:\x\a.exe", ""));
        let a = TargetBinding { pid: 1, start_time: 5 };
        let b = TargetBinding { pid: 2, start_time: 6 };
        let w = |owner, on_screen| WindowInfo {
            owner,
            rect: [0.0, 0.0, 1.0, 1.0],
            on_screen,
        };
        let list = vec![(1, w(a, false)), (2, w(b, true)), (3, w(a, true))];
        let image = |pid: u32| {
            Some(if pid == 1 {
                r"C:\a\notepad.exe".to_string()
            } else {
                r"C:\b\calc.exe".to_string()
            })
        };
        assert_eq!(find_target(&list, "notepad", &image).unwrap(), a);
        assert!(
            find_target(&list, "word", &image)
                .unwrap_err()
                .ends_with("start it first")
        );
    }

    #[test]
    fn a_console_program_in_windows_terminal_is_never_bound_to_the_terminal() {
        // Windows Terminal owns the windows of cmd and PowerShell. Private mode
        // must never fall back to it (it would share every window and every tab
        // of the Terminal), and the hint must not tell the user to bind it.
        let terminal = TargetBinding { pid: 1, start_time: 5 };
        let w = |on_screen| WindowInfo {
            owner: terminal,
            rect: [0.0, 0.0, 1.0, 1.0],
            on_screen,
        };
        let list = vec![(1, w(true)), (2, w(true))];
        let image = |_| Some(r"C:\Program Files\WindowsApps\Terminal\WindowsTerminal.exe".to_string());
        for (name, stem) in [
            ("cmd", "cmd"),
            ("powershell.exe", "powershell.exe"),
            (r"C:\x\pwsh", "pwsh"),
        ] {
            let e = find_target(&list, name, &image).unwrap_err();
            assert!(e.contains("Private mode cannot share it"), "{e}");
            assert!(e.contains(&format!("(conhost.exe {stem})")), "{e}");
            assert!(!e.contains("--private"), "never points at the Terminal: {e}");
        }
        // Naming the Terminal itself is refused (see the test below).
        assert!(find_target(&list, "windowsterminal", &image).is_err());
        // No Terminal on screen: the plain message.
        let hidden = vec![(1, w(false))];
        assert!(
            find_target(&hidden, "cmd", &image)
                .unwrap_err()
                .ends_with("start it first")
        );
    }

    #[test]
    fn windows_terminal_itself_is_refused_in_any_case() {
        // Windows Terminal holds many tabs, so binding it could show or type
        // into the wrong one: `--private WindowsTerminal` is refused even
        // when a Terminal window is on screen, and no window is bound.
        let terminal = TargetBinding { pid: 1, start_time: 5 };
        let w = WindowInfo {
            owner: terminal,
            rect: [0.0, 0.0, 1.0, 1.0],
            on_screen: true,
        };
        let list = vec![(1, w.clone())];
        let image = |_| Some(r"C:\Program Files\WindowsApps\Terminal\WindowsTerminal.exe".to_string());
        for name in [
            "WindowsTerminal",
            "windowsterminal",
            "WINDOWSTERMINAL",
            "WindowsTerminal.exe",
            "windowsterminal.EXE",
            r"C:\Program Files\WindowsApps\Terminal\WindowsTerminal.exe",
        ] {
            let e = find_target(&list, name, &image).unwrap_err();
            assert!(e.contains("cannot share Windows Terminal"), "{name}: {e}");
            assert!(e.contains("console window of its own"), "{name}: {e}");
            assert!(!e.contains("--private WindowsTerminal"), "{name}: {e}");
        }
        // Refused with no Terminal on screen too.
        assert!(
            find_target(&[], "WindowsTerminal", &image)
                .unwrap_err()
                .contains("cannot share Windows Terminal")
        );
        // The shell's own console window (conhost) is still accepted.
        let shell = TargetBinding { pid: 2, start_time: 7 };
        let list = vec![(1, w.clone()), (2, WindowInfo { owner: shell, ..w })];
        let image = |pid: u32| {
            Some(if pid == 1 {
                r"C:\Program Files\WindowsApps\Terminal\WindowsTerminal.exe".to_string()
            } else {
                r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe".to_string()
            })
        };
        assert_eq!(find_target(&list, "powershell", &image).unwrap(), shell);
        assert_eq!(find_target(&list, "PowerShell.exe", &image).unwrap(), shell);
    }
}
