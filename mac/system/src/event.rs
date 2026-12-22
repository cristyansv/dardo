//! What Freefall writes on the events it posts.

use std::ffi::c_void;
use std::mem;
use std::sync::LazyLock;

use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{CGEvent, CGEventField};

use crate::desk::Window;
use crate::place::Point;

/// On every one (`kCGEventSourceUserData`), so that it does not take them for
/// the user's.
pub const EVENT_TAG: i64 = 0x05C7_D1FE;

/// For which window an event of the mouse is that goes straight to a process:
/// nobody looks for it there, and AppKit drops one that names none. `at`: on
/// the screens.
pub fn address(event: &CGEvent, window: &Window, at: Point) {
    for field in [
        WINDOW,
        CGEventField::MouseEventWindowUnderMousePointer,
        CGEventField::MouseEventWindowUnderMousePointerThatCanHandleThisEvent,
    ] {
        CGEvent::set_integer_value_field(Some(event), field, window.id.into());
    }
    if let Some(place) = *PLACE {
        let inside = CGPoint::new(at.x - window.area.x, at.y - window.area.y);
        // SAFETY: it writes that on the event.
        unsafe { place(event, inside) };
    }
}

// No header of macOS has these two: the field with the window of an event,
// and what says where in that window it is, from its top left.
const WINDOW: CGEventField = CGEventField(51);
type Place = unsafe extern "C-unwind" fn(&CGEvent, CGPoint);

/// `None`: this macOS has it no more.
static PLACE: LazyLock<Option<Place>> = LazyLock::new(|| {
    // SAFETY: a name goes in, and an address or nothing comes out.
    let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"CGEventSetWindowLocation".as_ptr()) };
    // SAFETY: the function of that name takes these two.
    (!found.is_null()).then(|| unsafe { mem::transmute::<*mut c_void, Place>(found) })
});

#[cfg(test)]
mod tests {
    use objc2_core_graphics::{CGEventType, CGMouseButton};

    use super::*;
    use crate::place::Rect;

    /// Where in its window an event says it is.
    fn place(event: &CGEvent) -> CGPoint {
        type Read = unsafe extern "C-unwind" fn(&CGEvent) -> CGPoint;
        // SAFETY: the function of that name takes an event and gives a point.
        unsafe {
            let found = libc::dlsym(libc::RTLD_DEFAULT, c"CGEventGetWindowLocation".as_ptr());
            mem::transmute::<*mut c_void, Read>(found)(event)
        }
    }

    #[test]
    fn an_event_names_its_window_and_its_place_in_it() {
        let (kind, at) = (CGEventType::MouseMoved, CGPoint::new(120.0, 130.0));
        let event = CGEvent::new_mouse_event(None, kind, at, CGMouseButton::Left).unwrap();
        let window = Window {
            id: 8,
            pid: 42,
            owner: "Notes".into(),
            layer: 0,
            area: Rect::new(100.0, 90.0, 50.0, 50.0),
            alpha: 1.0,
        };
        address(&event, &window, Point::new(at.x, at.y));
        assert_eq!(CGEvent::integer_value_field(Some(&event), WINDOW), 8);
        assert_eq!(place(&event), CGPoint::new(20.0, 40.0));
        assert_eq!(CGEvent::location(Some(&event)), at);
    }
}
