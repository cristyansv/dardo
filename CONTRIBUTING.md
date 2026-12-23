# Contributing

```sh
./check.sh
```

is what has to pass: format, lints with every warning an error, and all tests.
It needs Rust 1.92 or later and nothing else, no key and no network. On a Mac it
takes some minutes the first time. [ARCHITECTURE.md](ARCHITECTURE.md) says where
things are and which rules the code keeps.

## Tests

- A test comes with the change, and fails without it.
- It checks what a part does for whoever uses it, not how. The stand-ins for the
  rest are in the `testing` module of each crate.
- No test uses the network, waits for real time, looks at the real screen or
  posts a real event. Time is tokio's paused clock.
- What needs a real Mac runs only when you ask for it, with the screen unlocked
  and the permissions given to your terminal. It acts in windows of its own:

  ```sh
  FREEFALL_MAC=1 cargo test -p freefall-hands -p freefall-eyes -p freefall-stage --test mac
  ```

  Two open something of the system for a moment and change nothing in it: the
  Control Center, and some pages of System Settings.

  ```sh
  FREEFALL_MAC=1 cargo test -p freefall-eyes --test on_top
  FREEFALL_MAC=1 cargo test -p freefall-hands --test settings
  ```

  One scrolls a page in a window of its own, and in a Chrome with a profile of
  its own, which closes again:

  ```sh
  FREEFALL_MAC=1 cargo test -p freefall-hands --test scroll
  ```

  One drags a tab in a window of its own, which nobody sees, and goes to others
  by their names:

  ```sh
  FREEFALL_MAC=1 cargo test -p freefall-hands --test tabs
  ```

  One says no to dialogs that nobody sees:

  ```sh
  FREEFALL_MAC=1 cargo test -p freefall-hands --test cancels
  ```

  One opens a tiny app without a window, which brings itself up to date.

  ```sh
  FREEFALL_MAC=1 cargo test -p freefall-update --test mac
  ```

- To see the windows of the app without the app:
  `cargo run -p freefall-ui --example shots -- some/folder`.

## A release

```sh
mac/program/package/release.sh NOTES.md
```

says what it would do with a `main` that is pushed, and `--publish` does it. Every
app that is out takes the new version as soon as nobody uses it. Its certificate
has to be the one of the last release: without it, no app takes anything any more.

## What a change must not do

1. Act in a dry run or in Guide, or around the gate.
2. Send anything to anybody whom the user did not agree to. No statistics, ever.
3. Put a key, a password or what is on somebody's screen in a log, an error or a
   test.
4. Bring an SDK of a vendor. A request is a URL, headers and JSON.
5. Bring a dependency without an exact version and a reason.

## Another model, judge or speech model

- **Who thinks**: a file in `brain/models/src` that offers `Model`, and its name
  in `make.rs`. If it speaks OpenAI's dialect, a line in `make.rs` is enough.
- **Who judges**: the same in `brain/decide/src`, with `Decider`.
- **A speech model**: its files with their hashes in
  `brain/speech/src/on_device/catalog.rs`, and how to run it beside the others in
  `engine`. Measure it first against those that are there:
  [BENCHMARKS.md](BENCHMARKS.md).
- **Who gets it**: its name for the user in `brain/kernel/src/recipient.rs`.
