//! Freefall for the Mac: the app, and with arguments the command line.
#![cfg(target_os = "macos")]

mod app;
mod brains;
mod crash;
mod diary;
mod engine;
mod mac;
mod providers;
mod sound;
#[cfg(test)]
mod together;

/// The only one: whoever shows or tells it gets it from here.
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    match std::env::args_os().len() {
        0 | 1 => app::run(),
        _ => freefall::main(),
    }
}
