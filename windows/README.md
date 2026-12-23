# Freefall for Windows

One program, for the terminal and the Start menu. The brain is part of it:
nothing else has to run, and it opens no port.

```
freefall                                      # asks you what to do, time after time
freefall --text "find the invoice of March"   # does that and ends
freefall --mode background --private notepad --text "write down the date"
freefall --help
```

As it starts, Freefall only tells what it would do. `--mode background` lets
it act, in the one app `--private` names, without your mouse; `--mode guide`
explains. `--fake` tries it on a screen that is none, on any system.

In the background the app gets clicks, drags, text and single keys. No shortcut
such as Ctrl+S reaches it and nothing stays held down, so Freefall goes through
its menus and buttons. It opens no app and finds no tab by its name, as the app
for the Mac does. And what you did not ask for, such as to send or delete
something, it does not do: a terminal has no way to ask you. It says what it
left.

Whoever names no model gets the first that works: a key in the environment, or
Ollama. The plan of a Claude Code or Codex CLI is not used on Windows: Freefall
only runs one that nobody else could have put there, and here it cannot tell
whose file it is. Before the first picture Freefall says who gets to see what,
and asks for your yes, once per service (kept in `%USERPROFILE%\.freefall`).
Esc twice stops everything.

`--private` takes the name of the program (`notepad`) and picks its topmost
window. An app from the Store is found by its own program (`CalculatorApp`),
not by ApplicationFrameHost, which draws the frame of them all. Windows
Terminal is refused, because its tabs can hold other programs: start a shell
in a console of its own (`conhost.exe powershell`) and name the shell. When
nothing fits, the error lists the windows it looked at and why each did not
count. Their titles can name your files.

## What it does with Windows

What decides is plain Rust and tested on any system; `src/win` only calls
Windows.

| Part | Windows | Decided in |
|---|---|---|
| Which app, which windows | `OpenProcess` and `GetProcessTimes` (a number and the moment the process was made), `EnumWindows`, `DWMWA_CLOAKED`, `DWMWA_EXTENDED_FRAME_BOUNDS` | `winlist` |
| Pictures of a display | Windows.Graphics.Capture of the monitor, read back through D3D11 | `frame.rs`, console `canvas.rs` |
| Pictures of one app | one capture per window of the app, put on black; a window handed to another app in between is left out | `winlist`, console `canvas.rs` and `privacy.rs` |
| Elements | UI Automation, `ElementFromHandleBuildCache` on the app's windows. What a password field holds, or anything below one, is never read | `uia.rs` |
| Hands, background | `InvokePattern`, `TogglePattern`, `SelectionItemPattern`, `ExpandCollapsePattern` and `ValuePattern.SetValue`; for points and keys, messages to the app's own windows. The pointer never moves | `uia.rs`, `background.rs` |
| Hands, drive | `SendInput`, every record marked as the agent's | `keys` |
| The user | `WH_KEYBOARD_LL` and `WH_MOUSE_LL` on a thread of their own, which swallow nothing. If that thread ends, so does Freefall. But Windows drops a hook that takes too long without saying so, and then Esc is not seen | `hooks.rs` |

Drive mode, with your mouse and keyboard, is written and tested but not
offered: nobody has seen it on a real desktop, and in a terminal you have no
way to answer when the agent asks. What it does: text goes out one character
at a time with 15 ms between them (faster, Windows 11 Notepad lost and doubled
some), every point is checked against the app before it is pressed, nothing is
typed unless that app is in front, and a key or a button of yours stops it and
lets go of whatever it held.

Freefall does not see Esc while a window that runs as administrator has the
focus: Windows keeps the keys of such a window from other programs. Click
another window first.

One point is one pixel (per-monitor DPI, version 2). With `--private` the
session stays on the display that showed most of the app when it started.

## Tests

`cargo test -p freefall-windows` runs what decides, on any system. From
another system, `cargo clippy --target x86_64-pc-windows-msvc -p
freefall-windows --all-targets` checks the types of the rest.

`tests/e2e_windows.rs` needs a real Windows desktop and
`FREEFALL_WINDOWS_E2E=1`. It opens a small window of its own
(`src/bin/fixture.rs`: a field, a password field with a secret in it, a
button), fills it in with the whole program and a scripted model, and checks
that the secret is in no list, that every picture is of that window alone, and
that the agent's own Escape is not taken for yours. **It has not run since the
brain became part of the program**: so far that was only type-checked, from a
Mac.

If every build script fails with `LNK1104: cannot open file`, the path of the
checkout is too long for the linker: set `CARGO_TARGET_DIR` to a short folder.

## The installer

```
pwsh windows/packaging/build-msi.ps1
pwsh windows/packaging/check-msi.ps1 -Msi windows/packaging/out/Freefall-<version>-x64.msi
```

The first builds `Freefall-<version>-x64.msi` with WiX 5: `freefall.exe` in
Program Files and on PATH, and an entry in the Start menu. The program needs
no Visual C++ runtime and holds no path of the machine that built it; the
build fails otherwise. The second installs it on a throwaway machine, looks
for all that, and removes it. Neither signs or publishes anything, so Windows
will ask before it runs. Neither has run since the brain became part of the
program.
