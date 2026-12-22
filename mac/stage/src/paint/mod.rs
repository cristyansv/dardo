//! What is on the screen, as layers. Here nothing is decided: the layers copy
//! what the scene, the motion and the layout say.

mod asking;
mod beam;
mod canvas;
mod capsule;
mod companion;
mod drawings;
mod drawn;
mod figure;
mod glass;
#[cfg(any(test, feature = "testing"))]
mod icon;
mod lines;
#[cfg(any(test, feature = "testing"))]
mod logo;
mod looping;
mod outline;
mod page;
mod parts;
#[cfg(any(test, feature = "testing"))]
mod picture;
mod place;
mod ribbon;
mod rings;
mod speech;
mod stop;
mod swap;
mod words;

pub(crate) use asking::Button;
pub(crate) use canvas::{Canvas, at_once, colour, cut, locate};
pub(crate) use companion::Companion;
pub(crate) use drawings::Drawings;
pub(crate) use glass::{Glass, Pane};
#[cfg(any(test, feature = "testing"))]
pub(crate) use icon::{ICON, icon};
#[cfg(any(test, feature = "testing"))]
pub(crate) use logo::logo;
pub(crate) use outline::Outline;
#[cfg(test)]
pub(crate) use outline::holds;
pub(crate) use page::page;
pub(crate) use parts::sign;
#[cfg(any(test, feature = "testing"))]
pub(crate) use picture::picture;
pub(crate) use place::{laid, rect};
pub(crate) use rings::Rings;
pub(crate) use words::{Style, Words, warm};
