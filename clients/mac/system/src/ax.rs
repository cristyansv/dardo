//! An element of a running app, through the Accessibility API.

use std::any::Any;
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::Arc;

use objc2_application_services::{AXCopyMultipleAttributeOptions, AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFNumber, CFRange, CFRetained, CFString, CFType, CGPoint, CGSize, Type,
};

use crate::element::{Attribute, Element, Handle};
use crate::place::Point;

pub struct Node(CFRetained<AXUIElement>);

// SAFETY: an element is a constant value, a process and a number in it, and
// the calls on it are messages to that process, from any thread.
unsafe impl Send for Node {}
// SAFETY: as above.
unsafe impl Sync for Node {}

impl Node {
    /// The root of an app's elements.
    pub fn app(pid: i32) -> Node {
        // SAFETY: it takes any number; one of no process answers nothing.
        Node(unsafe { AXUIElement::new_application(pid) })
    }

    /// Wait at most that long for each answer of this app: one that hangs
    /// would hold us up for seconds.
    pub fn patient_for(self, seconds: f32) -> Node {
        // SAFETY: a plain call on an element we hold.
        let _ = unsafe { self.0.set_messaging_timeout(seconds) };
        self
    }
}

/// What a call wrote where it was told.
///
/// # Safety
///
/// The `W` it writes is a `T`, and the caller's to release; or it is nothing.
unsafe fn copied<T: Type, W>(call: impl FnOnce(NonNull<*const W>) -> AXError) -> Option<CFRetained<T>> {
    let mut out: *const W = ptr::null();
    let done = call(NonNull::from(&mut out)) == AXError::Success;
    let out = NonNull::new(out.cast_mut().cast::<T>())?;
    // SAFETY: as the caller said.
    let out = unsafe { CFRetained::from_raw(out) };
    done.then_some(out)
}

impl Element for Node {
    fn pid(&self) -> i32 {
        let mut pid = 0;
        // SAFETY: `pid` outlives the call.
        let _ = unsafe { self.0.pid(NonNull::from(&mut pid)) };
        pid
    }

    fn read(&self, names: &[&str]) -> Vec<Option<Attribute>> {
        let wanted: Vec<_> = names.iter().map(|name| CFString::from_str(name)).collect();
        let wanted = CFArray::from_retained_objects(&wanted);
        let options = AXCopyMultipleAttributeOptions::empty();
        // SAFETY: an array of strings goes in, and one of objects comes out:
        // one for each, an error for what the element does not have.
        let read: Option<CFRetained<CFArray<CFType>>> =
            unsafe { copied(|out| self.0.copy_multiple_attribute_values(wanted.as_opaque(), options, out)) };
        match read.filter(|read| read.len() == names.len()) {
            Some(read) => read.iter().map(|value| attribute(&value)).collect(),
            None => vec![None; names.len()],
        }
    }

    fn can_set(&self, name: &str) -> bool {
        let mut settable = 0;
        // SAFETY: `settable` outlives the call.
        let asked = unsafe {
            self.0
                .is_attribute_settable(&CFString::from_str(name), NonNull::from(&mut settable))
        };
        asked == AXError::Success && settable != 0
    }

    fn set(&self, name: &str, value: Attribute) -> bool {
        let name = CFString::from_str(name);
        // SAFETY: the app refuses a value of a kind it did not expect.
        let set = |value: &CFType| unsafe { self.0.set_attribute_value(&name, value) } == AXError::Success;
        match value {
            Attribute::Text(text) => set(&CFString::from_str(&text)),
            Attribute::Flag(on) => set(CFBoolean::new(on)),
            Attribute::Number(number) => set(&CFNumber::new_f64(number)),
            Attribute::Point(Point { x, y }) => {
                wrapped(AXValueType::CGPoint, CGPoint { x, y }).is_some_and(|v| set(&v))
            }
            Attribute::Size(width, height) => {
                wrapped(AXValueType::CGSize, CGSize { width, height }).is_some_and(|v| set(&v))
            }
            Attribute::Range(start, length) => {
                let range = CFRange {
                    location: start as isize,
                    length: length as isize,
                };
                wrapped(AXValueType::CFRange, range).is_some_and(|v| set(&v))
            }
            Attribute::Element(element) => node(&*element).is_some_and(|node| set(&node.0)),
            Attribute::Elements(_) => false,
        }
    }

    fn actions(&self) -> Vec<String> {
        // SAFETY: an array of strings comes out.
        let names: Option<CFRetained<CFArray<CFString>>> = unsafe { copied(|out| self.0.copy_action_names(out)) };
        names.map_or(Vec::new(), |names| names.iter().map(|name| name.to_string()).collect())
    }

    fn perform(&self, action: &str) -> bool {
        // SAFETY: a plain call on an element we hold.
        unsafe { self.0.perform_action(&CFString::from_str(action)) == AXError::Success }
    }

    fn at(&self, point: Point) -> Option<Handle> {
        // SAFETY: an element comes out.
        let found = unsafe { copied(|out| self.0.copy_element_at_position(point.x as f32, point.y as f32, out)) };
        found.map(|element| Arc::new(Node(element)) as Handle)
    }

    fn is(&self, other: &dyn Element) -> bool {
        node(other).is_some_and(|other| *self.0 == *other.0)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn node(element: &dyn Element) -> Option<&Node> {
    element.as_any().downcast_ref::<Node>()
}

fn wrapped<T>(kind: AXValueType, value: T) -> Option<CFRetained<AXValue>> {
    // SAFETY: `value` is of the kind it says, and is copied.
    unsafe { AXValue::new(kind, NonNull::from(&value).cast::<c_void>()) }
}

/// What is in it when it is of that kind; else `out` as it was.
fn unwrapped<T>(value: &AXValue, kind: AXValueType, mut out: T) -> T {
    // SAFETY: `T` is what that kind is made of.
    let _ = unsafe { value.value(kind, NonNull::from(&mut out).cast::<c_void>()) };
    out
}

fn attribute(value: &CFType) -> Option<Attribute> {
    if let Some(text) = value.downcast_ref::<CFString>() {
        return Some(Attribute::Text(text.to_string()));
    }
    if let Some(on) = value.downcast_ref::<CFBoolean>() {
        return Some(Attribute::Flag(on.as_bool()));
    }
    if let Some(number) = value.downcast_ref::<CFNumber>() {
        return number.as_f64().map(Attribute::Number);
    }
    if let Some(element) = value.downcast_ref::<AXUIElement>() {
        return Some(Attribute::Element(Arc::new(Node(element.retain()))));
    }
    if let Some(array) = value.downcast_ref::<CFArray>() {
        // SAFETY: accessibility puts only objects in an array.
        let array: &CFArray<CFType> = unsafe { array.cast_unchecked() };
        let elements = array.iter().filter_map(|value| attribute(&value)?.element());
        return Some(Attribute::Elements(elements.collect()));
    }
    let value = value.downcast_ref::<AXValue>()?;
    // SAFETY: a plain call on a value we hold.
    match unsafe { value.r#type() } {
        AXValueType::CGPoint => {
            let CGPoint { x, y } = unwrapped(value, AXValueType::CGPoint, CGPoint::default());
            Some(Attribute::Point(Point { x, y }))
        }
        AXValueType::CGSize => {
            let CGSize { width, height } = unwrapped(value, AXValueType::CGSize, CGSize::default());
            Some(Attribute::Size(width, height))
        }
        AXValueType::CFRange => {
            let CFRange { location, length } = unwrapped(value, AXValueType::CFRange, CFRange::new(0, 0));
            Some(Attribute::Range(location.try_into().ok()?, length.try_into().ok()?))
        }
        _ => None,
    }
}
