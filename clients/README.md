# The code of Freefall

One Rust workspace, and one program for each system. The brain is part of
every program: there is nothing else to start, and no port to open.

| Folder | What it is |
|---|---|
| `mac/program` | Freefall for the Mac: an app in the menu bar that you talk to. How it is built: [mac/ARCHITECTURE.md](mac/ARCHITECTURE.md) |
| `windows` | Freefall for Windows, in a terminal: [windows/README.md](windows/README.md) |
| `linux` | Freefall for Linux, in a terminal: [linux/README.md](linux/README.md) |
| `core` | What those two share: what a user can type, consent, a session with the brain, what is private, what is safe |
| `brain` | Hears, thinks, decides what may run and checks the result: [brain/ARCHITECTURE.md](brain/ARCHITECTURE.md) |
| `protocol` | What the brain and an app say to each other. The same contract as JSON Schema: `../protocol` |

## A session on Windows and Linux

`core` holds everything but the calls to the system. Those are four traits in
`backend.rs` (look, read the elements, act, know a process) and a list of what
the user did; `windows` and `linux` fill them in, and `fakes.rs` does it for
tests and for `--fake`.

```
args -> consent -> open the system -> start the brain on its own thread
     -> show a picture, do a line, tell what came of it -> until the task ends
```

Everything runs on one thread, in turns, so nothing is clicked while a picture
is taken, and every turn first looks at what the user did.

## Rules every program keeps

- It starts in a dry run: every step is planned and none is taken. Guide mode
  explains, points and draws. In both the hands refuse to act, whatever the
  brain sends.
- Nothing is shown before the user agreed to who gets to see it.
- With an app chosen, the session is bound to one process, by its number and
  the moment it was made. Only that app's windows are in a picture, only its
  elements are read, and only it is acted on. When it is gone, the session
  ends. When it has no window, there is no picture.
- A password field is never read, nor anything below it.
- Esc twice stops everything, and whatever the agent held is let go.
- A program that cannot ask the user answers every question of the agent with
  no, and says so.

## Build and test

```
cargo test --workspace            # everything that decides, on any system
cargo clippy --workspace --all-targets
cargo run -p freefall-linux -- --fake --text "show me a dry run"
```

A test of a real screen runs only when it is asked for, and acts only in
windows of its own; the pages above say how. Dependencies are pinned exactly
in `Cargo.toml` and with their checksums in `Cargo.lock`: build with
`--locked`. A new one needs a reason, a permissive license (`deny.toml`) and
an exact version.
