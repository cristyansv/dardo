//! One reading of characters for everything that decides.
//!
//! What is a letter, a digit or a space, and which letters differ only in
//! case, comes from tables of this crate. They are those of one version of
//! Unicode and stay so: a newer Rust or a newer crate must not change what a
//! safety rule catches.

pub mod pattern;
#[rustfmt::skip]
mod tables;
#[cfg(test)]
mod testing;
pub mod text;
pub mod tongue;
pub mod unicode;
