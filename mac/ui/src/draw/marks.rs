//! What a row says without words.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSAccessibility;
use objc2_foundation::{NSRect, NSSize, NSString};

use super::dart;
use super::drawn::Drawn;
use super::look::{AMBER, PALE, lit};
use super::make;
use super::shapes::{area, blend, capsule, glowing};
use super::symbols::{put, symbol};
use crate::page::Mark;

const SIDE: f64 = 16.0;
/// Of the dart before the words.
pub const BEFORE: f64 = 18.0;
const GLOW: f64 = 4.0;
/// Of the light of what goes on.
const DOT: f64 = 9.0;

pub fn make(mark: Mark, mtm: MainThreadMarker) -> Retained<Drawn> {
    match mark {
        Mark::Dart(_) => make::dart(NSSize::new(BEFORE, BEFORE), mtm),
        _ => Drawn::new(NSSize::new(SIDE, SIDE), GLOW, mtm),
    }
}

pub fn show(view: &Drawn, mark: Mark) {
    let says = match mark {
        Mark::Runs => "Goes on",
        Mark::Done => "Done",
        Mark::Failed => "Not done",
        // The words beside it say that.
        Mark::Dart(light) => return view.show(Box::new(move |area| dart::draw(area, BEFORE, light))),
    };
    view.show(Box::new(move |area| draw(mark, area)));
    view.setAccessibilityElement(true);
    view.setAccessibilityLabel(Some(&NSString::from_str(says)));
}

fn draw(mark: Mark, whole: NSRect) {
    let sign = |name: &str, ink| {
        if let Some(sign) = symbol(name, 11.0) {
            put(&sign, ink, whole);
        }
    };
    match mark {
        Mark::Done => sign("checkmark", PALE),
        Mark::Failed => sign("xmark", AMBER),
        Mark::Runs | Mark::Dart(_) => {
            let middle = whole.mid();
            let dot = capsule(area(middle.x - DOT / 2.0, middle.y - DOT / 2.0, DOT, DOT));
            glowing(lit()[1].faded(0.8), GLOW, 0.0, || super::shapes::fill(&dot, lit()[1]));
            blend(&dot, &lit()[..3], 45.0);
        }
    }
}
