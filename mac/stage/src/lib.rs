//! What Freefall shows over the screen: the companion with its pill and its
//! bubble, and what the agent draws. [`Stage`] knows what there is to show,
//! on the engine's thread; [`Overlay`] paints it, on the main one.
#![cfg(target_os = "macos")]

mod announcer;
mod answer;
mod blur;
mod board;
pub mod brand;
mod breaking;
mod bubble;
mod choices;
mod colour;
mod curve;
pub mod dart;
mod drawing;
mod fitting;
mod flight;
mod flow;
mod following;
mod geometry;
pub mod keys;
mod landing;
mod layout;
pub mod lettering;
mod life;
mod list;
pub mod logo;
mod mood;
mod motion;
mod notice;
mod overlay;
mod paint;
mod placing;
mod plan;
mod press;
mod progress;
mod question;
mod reading;
mod scene;
mod shape;
pub mod shapes;
mod sheet;
mod signs;
mod stage;
mod standing;
mod stay;
mod stress;
mod taken;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod theme;
mod touch;
mod underline;
mod wait;
mod whats_new;

pub use answer::plain;
pub use blur::Blur;
pub use choices::{Choices, Speed, TextSize};
pub use following::{Seen, Watch};
pub use landing::Landing;
pub use overlay::{COMPANION, LIST, Overlay};
pub use paint::{Setting, Text, letters_as_they_are, spoken};
pub use reading::Scroll;
pub use scene::Scene;
pub use stage::Stage;
pub use touch::{Touch, Waits};
pub use whats_new::WhatsNew;
