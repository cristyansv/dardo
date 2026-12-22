//! The windows on the main thread, where libtest runs nothing, so this is a
//! program of its own. Nobody ever sees them.
//!
//! One test alone: `cargo test -p freefall-ui --test windows -- <name>`
//!
//! How long things take:
//! `cargo test --release -p freefall-ui --test windows -- --ignored`

#[cfg(target_os = "macos")]
mod mac;

fn main() {
    #[cfg(target_os = "macos")]
    mac::main();
}
