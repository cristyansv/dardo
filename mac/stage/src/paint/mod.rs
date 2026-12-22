//! What is on the screen, as layers. Here nothing is decided: the layers copy
//! what the scene, the motion and the layout say.

mod canvas;
mod companion;
mod drawings;
mod drawn;
mod figure;
mod looping;
mod outline;
mod page;
mod parts;
#[cfg(any(test, feature = "testing"))]
mod picture;
mod pill;
mod place;
mod ribbon;
mod rings;
mod speech;
mod swap;
mod words;

pub(crate) use canvas::{Canvas, at_once, colour};
pub(crate) use companion::Companion;
pub(crate) use drawings::Drawings;
pub(crate) use outline::Outline;
#[cfg(test)]
pub(crate) use outline::holds;
pub(crate) use page::page;
#[cfg(any(test, feature = "testing"))]
pub(crate) use picture::picture;
pub(crate) use pill::Button;
pub(crate) use place::rect;
pub(crate) use rings::Rings;
pub(crate) use words::{Style, Words};
