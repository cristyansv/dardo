# The Mac app

One program: the app, the brain and the command line are the same file. Opened from the Finder it is the app; with
arguments it is `freefall serve`, `freefall mcp` and the rest of `brain/cli`.

The rules of the brain (`../brain/ARCHITECTURE.md`) hold here too. This page has what is particular to the app.

## Crates

| Crate | What it does | Swift it replaces |
|---|---|---|
| `system` | Places on the screens, apps, windows, accessibility: the ports `Desk` and `Element` | `AX`, `Displays`, `OwnWindows`, `Mapping` |
| `eyes` | Pictures of the screen that may leave the Mac, and what accessibility lists in them | `Capture`, `FrameGate`, `SecureFieldMask`, `Elements`, `LiveSupport`, `CapturePlan` |
| `hands` | Runs a line: events, accessibility, opening things, the clipboard. Stops when the user takes over | `Executor`, `EventPoster`, `EventPlan`, `KeyboardLayout`, `InputTap`, `Safety`, `OpenTarget` |
| `voice` | The microphone, the agent's voice, Apple's speech recognition, permissions, the keychain | `Audio`, `Speech`, `OnDeviceSpeech`, `Keychain*` |
| `stage` | The companion, its pill, and what the agent draws over the screen | `FreefallClient/UI`, `Draw*`, `Companion*` |
| `app` | A session with the brain, and the app's state: tasks, settings, consent, history | `ClientSession`, `AppState`, `Disclosure`, `Memory` |
| `ui` | The menu bar item, the popover, settings, first steps, history | `PopoverView`, `SettingsView`, `Onboarding*`, `HistoryView` |

`system` knows none of the others. `eyes`, `hands`, `voice` and `stage` know only `system` and the small crates of plain
values that the brain shares, such as `freefall-lines`. `app` knows them by what they offer. `ui` knows `app` and `stage`,
and only the program knows everything.

## Inside a crate

- What decides is pure: values in, values out, no clock, no Mac. It has the tests.
- What touches the Mac is an adapter behind a trait of the crate, or a function so thin that there is nothing to test in it.
  It decides nothing.
- Every crate starts with `#![cfg(target_os = "macos")]`: the Windows and Linux builds skip it.
- Tests use the stand-ins of `freefall-system` (feature `testing`): `FakeDesk`, `FakeElement`. A test of the real Mac does
  not run unless it is asked for, says what it needs, and acts only in a window of its own.

## Threads

- **Main**: AppKit, and nothing that waits.
- **Engine**: one tokio thread with the brain and the session. It never blocks.
- **Hands**: a thread that runs one line at a time. The thread of the input tap can stop it between two events.
- **Eyes**: the queue ScreenCaptureKit calls, and one thread for what accessibility reads: an app that hangs answers late.
- **Sound**: the threads that Core Audio calls only pass the sound through a ring. A thread of its own opens the microphone,
  follows it from one device to another and gives out what it hears.

The engine publishes what there is to see as a value (`watch`), and the main thread paints it; what the user does goes back
as a value (`mpsc`). Neither side calls the other.

## Private by default

- A picture leaves the Mac only after the user agreed to who gets it.
- With an app chosen, only its windows are in the picture, and everything else is black before it is encoded.
- A password field is black. When the app cannot tell whether one is focused, nothing leaves.
- Nothing Freefall shows is in the pictures, except the agent's drawings when the user lets it see them.

## Safe by default

- `guide` never acts and `dry-run` never posts an event, whatever the brain sends: the hands refuse, not the caller.
- With an app chosen, keys go to that app's process and clicks only where its window is in front.
- Locking the Mac, logging out and Force Quit are never typed, in any mode.
- The user's own mouse or keyboard stops the agent, and Esc twice stops everything.
- What Freefall posts carries a tag, and nothing tagged can answer a question Freefall asks.
