//! What macOS draws around the box, in the shape of what it finds in it: a
//! shadow, and a line on its edge.

use std::mem;

use freefall_system::is_locked;
use freefall_ui::testing::host::*;
use freefall_ui::testing::samples;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{AnyThread, ClassType, MainThreadMarker, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSBitmapImageRep,
    NSScreen, NSWindow,
};
use objc2_core_graphics::{CGRectNull, CGWindowImageOption, CGWindowListOption};
use objc2_quartz_core::CATransaction;

use super::stage::{Mac, Stage, rect};

pub fn the_line_around_the_box_follows_its_corners(mtm: MainThreadMarker) {
    if is_locked() {
        return println!("left out: the screen is locked, and no app shows what is in its windows");
    }
    as_if_they_were_at_it(|| {
        // SAFETY: constants of AppKit.
        for look in unsafe { [NSAppearanceNameDarkAqua, NSAppearanceNameAqua] } {
            let stage = Stage::on(beside_the_displays(mtm), samples::ready(), mtm);
            stage.hot_key(Key::Open);
            let window = stage.window();
            window.setAppearance(NSAppearance::appearanceNamed(look).as_deref());
            window.orderFrontRegardless();
            for (what, view) in [
                ("opens", samples::ready()),
                ("grows", samples::broken()),
                ("shrinks", samples::ready()),
            ] {
                stage.app.hear(view);
                for way in ways_in(&window) {
                    // Its shadow gets denser towards it, and a line stands out.
                    let is_line = way.windows(2).any(|two| two[1] < two[0]);
                    assert!(!is_line, "{look}, as it {what}: {way:?}");
                }
            }
            window.orderOut(None);
        }
    });
}

/// Glass of macOS asks whether they are at its window, and has a shadow of its
/// own then. They are at another one.
fn as_if_they_were_at_it(test: impl FnOnce()) {
    extern "C-unwind" fn yes(_: &AnyObject, _: Sel) -> Bool {
        Bool::YES
    }
    let asked = NSWindow::class().instance_method(sel!(hasKeyAppearance));
    let asked = asked.expect("a window can be asked");
    // SAFETY: it takes nothing and answers with a BOOL, as `yes` does.
    let own = unsafe {
        let yes: Imp = mem::transmute(yes as extern "C-unwind" fn(&AnyObject, Sel) -> Bool);
        asked.set_implementation(yes)
    };
    test();
    // SAFETY: it is what was there.
    unsafe { asked.set_implementation(own) };
}

/// A Mac with a display that is not there, to the right of those that are.
fn beside_the_displays(mtm: MainThreadMarker) -> Mac {
    let ends = NSScreen::screens(mtm).into_iter().map(|screen| screen.frame().max().x);
    let area = rect(ends.fold(0.0, f64::max) + 1000.0, 0.0, 1920.0, 1080.0);
    Mac {
        display: Display {
            frame: area,
            visible: area,
            notch: None,
        },
        ..Mac::default()
    }
}

/// From outside of each corner into the box: how much there is in each pixel.
fn ways_in(window: &NSWindow) -> [Vec<f64>; 4] {
    // Then the next picture has all that has changed.
    CATransaction::flush();
    // SAFETY: a constant of CoreGraphics. With it the picture is as large as
    // the window with what is around it.
    #[expect(deprecated, reason = "ScreenCaptureKit finds no window beside the displays")]
    let image = objc2_core_graphics::CGWindowListCreateImage(
        unsafe { CGRectNull },
        CGWindowListOption::OptionIncludingWindow,
        window.windowNumber() as u32,
        CGWindowImageOption::BestResolution,
    );
    let image = image.expect("macOS shows it");
    let picture = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
    let ink = |x, y| picture.colorAtX_y(x, y).map_or(0.0, |color| color.alphaComponent());
    let (wide, high) = (picture.pixelsWide(), picture.pixelsHigh());
    let across: Vec<isize> = (0..wide).filter(|x| ink(*x, high / 2) > 0.98).collect();
    let down: Vec<isize> = (0..high).filter(|y| ink(wide / 2, *y) > 0.98).collect();
    let ([left, .., right], [top, .., bottom]) = (&across[..], &down[..]) else {
        panic!("the box is not in its picture");
    };
    let height = window.frame().size.height * window.backingScaleFactor();
    assert!(((bottom - top) as f64 - height).abs() < 3.0, "it is as large as it was");
    [
        (left, 1, top, 1),
        (right, -1, top, 1),
        (left, 1, bottom, -1),
        (right, -1, bottom, -1),
    ]
    .map(|(x, right, y, down)| (-6..20).map(|step| ink(x + step * right, y + step * down)).collect())
}
