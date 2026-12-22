//! The windows that hold the pages.

mod frame;
mod history;
mod icon;
pub mod menu;
mod menu_box;
mod one_page;

use std::rc::Rc;

pub use frame::Frame;
pub use history::History;
pub use icon::Icon;
pub use menu_box::MenuBox;
pub use one_page::OnePage;

/// A window has closed.
pub type Moved = Rc<dyn Fn()>;
