#!/bin/sh
# Everything that has to hold before a change goes in.
set -eu
cd "$(dirname "$0")"
lint() { cargo clippy --locked --all-targets "$@" -- -D warnings; }

cargo fmt --all --check
lint --workspace
# What the whole workspace hides: a brain without the engine for speech models,
# and each program of the terminal alone.
lint -p freefall -p freefall-speech --no-default-features
lint -p freefall-linux -p freefall-windows
# And the app without what only its tests ask for.
[ "$(uname)" != Darwin ] || cargo clippy --locked -p freefall-mac -- -D warnings
# Not the examples, which the lints have seen. No comment holds a test.
cargo test --locked --workspace --tests --no-fail-fast
