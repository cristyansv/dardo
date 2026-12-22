//! The desk of this Mac.

use std::ptr;
use std::sync::Arc;

use objc2::{ClassType, msg_send};
use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication, NSWindow, NSWorkspace};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect, ConcreteType};
use objc2_core_graphics::{
    CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayMode, CGEvent, CGEventSource, CGEventSourceStateID,
    CGEventType, CGGetActiveDisplayList, CGMainDisplayID, CGRectMakeWithDictionaryRepresentation,
    CGSessionCopyCurrentDictionary, CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowAlpha, kCGWindowBounds,
    kCGWindowLayer, kCGWindowNumber, kCGWindowOwnerName, kCGWindowOwnerPID,
};
use objc2_foundation::NSPoint;

use crate::ax::Node;
use crate::desk::{App, Desk, Window};
use crate::element::{Answer, Attribute, Element, Handle, Unanswered};
use crate::place::{Display, Point, Rect};
use crate::process::Process;

/// How long an app may take to answer about one of its elements.
const PATIENCE: f32 = 1.0;
/// And one that is only one of many.
const GLANCE: f32 = 0.2;

pub struct Mac;

/// How many times somebody clicked since the Mac started, in any app. It needs
/// no permission.
pub fn clicks() -> u32 {
    CGEventSource::counter_for_event_type(CGEventSourceStateID::HIDSystemState, CGEventType::LeftMouseDown)
}

/// Whether the screen is locked: nobody sees what is on it.
pub fn is_locked() -> bool {
    let session = CGSessionCopyCurrentDictionary();
    // SAFETY: its keys are strings, and its values are some object.
    let session =
        session.map(|session| unsafe { CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(session) });
    let locked = session.and_then(|session| session.get(&CFString::from_static_str("CGSSessionScreenIsLocked")));
    locked.is_some_and(|locked| locked.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool))
}

impl Desk for Mac {
    fn displays(&self) -> Vec<Display> {
        const MOST: u32 = 16;
        let mut ids = [0; MOST as usize];
        let mut count = 0;
        // SAFETY: there is room for as many as it is told.
        unsafe { CGGetActiveDisplayList(MOST, ids.as_mut_ptr(), &raw mut count) };
        let mut displays: Vec<_> = ids[..count.min(MOST) as usize].iter().map(|id| display(*id)).collect();
        displays.sort_by_key(|display| display.id != CGMainDisplayID());
        displays
    }

    fn pointer(&self) -> Point {
        let now = CGEvent::new(None);
        let at = CGEvent::location(now.as_deref());
        Point::new(at.x, at.y)
    }

    fn windows(&self) -> Vec<Window> {
        let shown = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
        let Some(windows) = CGWindowListCopyWindowInfo(shown, 0) else {
            return Vec::new();
        };
        // SAFETY: it is documented as an array of dictionaries by name.
        let windows = unsafe { windows.cast_unchecked::<CFDictionary<CFString, CFType>>() };
        windows.iter().filter_map(|window| read_window(&window)).collect()
    }

    fn hit(&self, at: Point) -> Option<u32> {
        // AppKit counts from the bottom of the main display, and finds none at all
        // before there is an `NSApplication`.
        let bottom = CGDisplayBounds(CGMainDisplayID()).size.height;
        let at = NSPoint::new(at.x, bottom - at.y);
        // SAFETY: it asks the window server about the windows of every app,
        // and touches none of this one, so any thread may ask.
        let number: isize =
            unsafe { msg_send![NSWindow::class(), windowNumberAtPoint: at, belowWindowWithWindowNumber: 0_isize] };
        u32::try_from(number).ok().filter(|number| *number > 0)
    }

    fn in_menu_bar(&self, at: Point) -> Option<i32> {
        Some(Node::whole_system().at(at)?.pid())
    }

    fn apps(&self) -> Vec<App> {
        let running = NSWorkspace::sharedWorkspace().runningApplications();
        running.iter().map(|app| describe(&app)).collect()
    }

    fn front(&self) -> Option<App> {
        let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Some(describe(&front))
    }

    fn typing(&self) -> Answer<i32> {
        match Node::whole_system().ask(&["AXFocusedApplication"]).remove(0)? {
            Some(Attribute::Element(app)) => Ok(Some(app.pid())),
            Some(_) => Err(Unanswered::Failed),
            None => Ok(None),
        }
    }

    fn types_in_secret(&self) -> bool {
        // SAFETY: it takes nothing, and answers from any thread.
        unsafe { IsSecureEventInputEnabled() != 0 }
    }

    fn process(&self, pid: i32) -> Option<Process> {
        Process::of(pid)
    }

    fn elements(&self, pid: i32) -> Handle {
        Arc::new(Node::app(pid).patient_throughout(PATIENCE))
    }

    fn glance(&self, pid: i32) -> Handle {
        Arc::new(Node::app(pid).patient_throughout(GLANCE))
    }
}

fn display(id: u32) -> Display {
    let mode = CGDisplayCopyDisplayMode(id);
    let mode = mode.as_deref();
    let (points, pixels) = (CGDisplayMode::width(mode), CGDisplayMode::pixel_width(mode));
    Display {
        id,
        area: rect(CGDisplayBounds(id)),
        scale: match points {
            0 => 1.0,
            _ => pixels as f64 / points as f64,
        },
    }
}

fn rect(from: CGRect) -> Rect {
    Rect::new(from.origin.x, from.origin.y, from.size.width, from.size.height)
}

fn describe(app: &NSRunningApplication) -> App {
    let path = app.bundleURL().and_then(|url| url.to_file_path());
    let program = app.executableURL().and_then(|url| url.lastPathComponent());
    App {
        pid: app.processIdentifier(),
        name: app.localizedName().map(|name| name.to_string()).unwrap_or_default(),
        bundle: app.bundleIdentifier().map(|id| id.to_string()),
        path,
        program: program.map(|name| name.to_string()),
        in_dock: app.activationPolicy() == NSApplicationActivationPolicy::Regular,
    }
}

fn read_window(window: &CFDictionary<CFString, CFType>) -> Option<Window> {
    fn of<T: ConcreteType>(window: &CFDictionary<CFString, CFType>, key: &CFString) -> Option<CFRetained<T>> {
        window.get(key)?.downcast().ok()
    }
    let number = |key| of::<CFNumber>(window, key);
    // SAFETY: names of the system, there for as long as the program runs.
    let (id, pid, layer, alpha, name, bounds) = unsafe {
        (
            number(kCGWindowNumber)?,
            number(kCGWindowOwnerPID)?,
            number(kCGWindowLayer)?,
            number(kCGWindowAlpha),
            of::<CFString>(window, kCGWindowOwnerName),
            of::<CFDictionary>(window, kCGWindowBounds)?,
        )
    };
    let mut area = CGRect::default();
    // SAFETY: `area` outlives the call.
    let has_area = unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), ptr::from_mut(&mut area)) };
    has_area.then(|| {
        Some(Window {
            id: id.as_i64()?.try_into().ok()?,
            pid: pid.as_i32()?,
            owner: name.map(|name| name.to_string()).unwrap_or_default(),
            layer: layer.as_i64()?,
            area: rect(area),
            alpha: alpha.and_then(|alpha| alpha.as_f64()).unwrap_or(1.0),
        })
    })?
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}
