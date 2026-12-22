#!/bin/sh
# Everything that has to hold before a change goes in. CI runs it too.
set -eu
cd "$(dirname "$0")"
lint() { cargo clippy --locked --all-targets "$@" -- -D warnings; }

cargo fmt --all --check
lint --workspace
# What the whole workspace hides: a brain without the engine for speech models,
# and each program of the terminal alone.
lint -p freefall -p freefall-speech --no-default-features
lint -p freefall-linux -p freefall-windows
cargo test --locked --workspace
