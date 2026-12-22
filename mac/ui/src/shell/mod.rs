//! The windows that hold the pages.

mod command_box;
mod first_steps;
mod frame;
mod history;
mod icon;
pub mod menu;
mod settings;

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSLayoutAttribute, NSStackView, NSUserInterfaceLayoutOrientation, NSView};
use objc2_foundation::NSArray;

pub use command_box::CommandBox;
pub use first_steps::FirstSteps;
pub use frame::Frame;
pub use history::History;
pub use icon::Icon;
pub use settings::Settings;

/// Another pane shows, or a window has closed.
pub type Moved = Rc<dyn Fn()>;

/// One above the other, or side by side, with nothing between them.
fn together(views: &[&NSView], is_column: bool, mtm: MainThreadMarker) -> Retained<NSStackView> {
    let all = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    let (orientation, alignment) = match is_column {
        true => (NSUserInterfaceLayoutOrientation::Vertical, NSLayoutAttribute::Leading),
        false => (NSUserInterfaceLayoutOrientation::Horizontal, NSLayoutAttribute::Top),
    };
    all.setOrientation(orientation);
    all.setAlignment(alignment);
    all.setSpacing(0.0);
    all
}

/// As wide as this, whatever is next to it.
fn keep_width(view: &NSView, width: f64) {
    view.widthAnchor().constraintEqualToConstant(width).setActive(true);
}
