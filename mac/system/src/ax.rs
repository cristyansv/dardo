//! An element of a running app, through the Accessibility API.

use std::any::Any;
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::Arc;

use objc2::MainThreadMarker;
use objc2_application_services::{
    AXCopyMultipleAttributeOptions, AXError, AXTextMarkerRange, AXUIElement, AXValue, AXValueType,
};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNull, CFNumber, CFRange, CFRetained, CFString, CFType, CGPoint, CGSize, Type,
};

use crate::element::{Answer, Attribute, Element, Handle, Unanswered};
use crate::place::Point;

pub struct Node {
    element: CFRetained<AXUIElement>,
    /// For what is found from it. `None`: as long as the system waits.
    patience: Option<f32>,
}

// SAFETY: an element is a constant value, a process and a number in it, and
// the calls on it are messages to that process, from any thread.
unsafe impl Send for Node {}
// SAFETY: as above.
unsafe impl Sync for Node {}

impl Node {
    fn new(element: CFRetained<AXUIElement>) -> Node {
        Node {
            element,
            patience: None,
        }
    }

    /// The root of an app's elements.
    pub fn app(pid: i32) -> Node {
        // SAFETY: it takes any number; one of no process answers nothing.
        Node::new(unsafe { AXUIElement::new_application(pid) })
    }

    /// All apps at once: it knows which one gets the keys. Never give it a
    /// patience of its own: every call of this program would have it.
    pub(crate) fn whole_system() -> Node {
        // SAFETY: it takes nothing.
        Node::new(unsafe { AXUIElement::new_system_wide() })
    }

    /// Wait at most that long for each answer of this app: one that hangs
    /// would hold us up for seconds. The same for every element found from this
    /// one: by themselves they do not know of it.
    pub fn patient_throughout(self, seconds: f32) -> Node {
        // SAFETY: a plain call on an element we hold.
        let _ = unsafe { self.element.set_messaging_timeout(seconds) };
        Node {
            patience: Some(seconds),
            ..self
        }
    }

    /// Whether it may be told to do something from this thread.
    fn may_be_told(&self) -> bool {
        may_tell(self.pid(), MainThreadMarker::new().is_some())
    }

    fn found(&self, element: CFRetained<AXUIElement>) -> Handle {
        let node = Node::new(element);
        Arc::new(match self.patience {
            Some(seconds) => node.patient_throughout(seconds),
            None => node,
        })
    }

    fn one(&self, name: &str) -> Result<CFRetained<CFType>, AXError> {
        let name = CFString::from_str(name);
        // SAFETY: an object comes out.
        unsafe { copied(|out| self.element.copy_attribute_value(&name, out)) }
    }

    fn about(&self, question: &str, of: &CFType) -> Result<CFRetained<CFType>, AXError> {
        let question = CFString::from_str(question);
        // SAFETY: an object comes out; the app refuses one it did not expect.
        unsafe { copied(|out| self.element.copy_parameterized_attribute_value(&question, of, out)) }
    }

    /// What came for one attribute: its value, or in its place an error or
    /// null, which says that it has none.
    fn answer(&self, value: &CFType) -> Answer<Attribute> {
        if value.downcast_ref::<CFNull>().is_some() {
            return Ok(None);
        }
        let error = value.downcast_ref::<AXValue>().filter(|value| {
            // SAFETY: a plain call on a value we hold.
            unsafe { value.r#type() == AXValueType::AXError }
        });
        match error {
            Some(error) => unanswered(unwrapped(error, AXValueType::AXError, AXError::Failure)),
            None => self.attribute(value).map(Some).ok_or(Unanswered::Failed),
        }
    }

    fn attribute(&self, value: &CFType) -> Option<Attribute> {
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
            return Some(Attribute::Element(self.found(element.retain())));
        }
        if let Some(array) = value.downcast_ref::<CFArray>() {
            // SAFETY: accessibility puts only objects in an array.
            let array: &CFArray<CFType> = unsafe { array.cast_unchecked() };
            let elements: Option<_> = array.iter().map(|value| self.attribute(&value)?.element()).collect();
            return elements.map(Attribute::Elements);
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
}

/// What a call wrote where it was told.
///
/// # Safety
///
/// The `W` it writes is a `T`, and the caller's to release; or it is nothing.
unsafe fn copied<T: Type, W>(call: impl FnOnce(NonNull<*const W>) -> AXError) -> Result<CFRetained<T>, AXError> {
    let mut out: *const W = ptr::null();
    let done = call(NonNull::from(&mut out));
    let out = NonNull::new(out.cast_mut().cast::<T>());
    // SAFETY: as the caller said.
    let out = out.map(|out| unsafe { CFRetained::from_raw(out) });
    match done {
        AXError::Success => out.ok_or(AXError::Failure),
        error => Err(error),
    }
}

/// Whether an app does what it was told to. One that did not answer in time has
/// heard it: it is busy, or it shows an alert or a menu and answers when that
/// has closed.
fn is_done(told: AXError) -> bool {
    matches!(told, AXError::Success | AXError::CannotComplete)
}

/// Within this program no message goes out: AppKit does it in the thread that
/// asks, and ends the program when that is not the main one.
fn may_tell(pid: i32, on_main: bool) -> bool {
    on_main || pid != std::process::id() as i32
}

fn unanswered<T>(error: AXError) -> Answer<T> {
    match error {
        AXError::NoValue | AXError::AttributeUnsupported => Ok(None),
        AXError::APIDisabled => Err(Unanswered::NotAllowed),
        AXError::CannotComplete => Err(Unanswered::NoReply),
        _ => Err(Unanswered::Failed),
    }
}

impl Element for Node {
    fn pid(&self) -> i32 {
        let mut pid = 0;
        // SAFETY: `pid` outlives the call.
        let _ = unsafe { self.element.pid(NonNull::from(&mut pid)) };
        pid
    }

    fn ask(&self, names: &[&str]) -> Vec<Answer<Attribute>> {
        if let [name] = names {
            // The whole system answers only to this way of asking.
            return vec![match self.one(name) {
                Ok(value) => self.answer(&value),
                Err(error) => unanswered(error),
            }];
        }
        let wanted: Vec<_> = names.iter().map(|name| CFString::from_str(name)).collect();
        let wanted = CFArray::from_retained_objects(&wanted);
        let options = AXCopyMultipleAttributeOptions::empty();
        // SAFETY: an array of strings goes in, and one of objects comes out:
        // one for each, an error for what the element does not have.
        let read: Result<CFRetained<CFArray<CFType>>, _> = unsafe {
            copied(|out| {
                self.element
                    .copy_multiple_attribute_values(wanted.as_opaque(), options, out)
            })
        };
        match read {
            Ok(read) if read.len() == names.len() => read.iter().map(|value| self.answer(&value)).collect(),
            Ok(_) => vec![Err(Unanswered::Failed); names.len()],
            Err(error) => vec![unanswered(error); names.len()],
        }
    }

    fn can_set(&self, name: &str) -> bool {
        let mut settable = 0;
        // SAFETY: `settable` outlives the call.
        let asked = unsafe {
            self.element
                .is_attribute_settable(&CFString::from_str(name), NonNull::from(&mut settable))
        };
        asked == AXError::Success && settable != 0
    }

    fn set(&self, name: &str, value: Attribute) -> bool {
        if !self.may_be_told() {
            return false;
        }
        let name = CFString::from_str(name);
        // SAFETY: the app refuses a value of a kind it did not expect.
        let set = |value: &CFType| is_done(unsafe { self.element.set_attribute_value(&name, value) });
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
            Attribute::Element(element) => node(&*element).is_some_and(|node| set(&node.element)),
            Attribute::Elements(_) => false,
        }
    }

    fn actions(&self) -> Vec<String> {
        // SAFETY: an array of strings comes out.
        let names: Result<CFRetained<CFArray<CFString>>, _> =
            unsafe { copied(|out| self.element.copy_action_names(out)) };
        names.map_or(Vec::new(), |names| names.iter().map(|name| name.to_string()).collect())
    }

    fn perform(&self, action: &str) -> bool {
        // SAFETY: a plain call on an element we hold.
        self.may_be_told() && is_done(unsafe { self.element.perform_action(&CFString::from_str(action)) })
    }

    fn at(&self, point: Point) -> Option<Handle> {
        let (x, y) = (point.x as f32, point.y as f32);
        // SAFETY: an element comes out.
        let found = unsafe { copied(|out| self.element.copy_element_at_position(x, y, out)) };
        found.ok().map(|element| self.found(element))
    }

    fn at_caret(&self) -> Answer<Handle> {
        let range = match self.one("AXSelectedTextMarkerRange") {
            Ok(range) => range.downcast::<AXTextMarkerRange>(),
            Err(error) => return unanswered(error),
        };
        let range = range.map_err(|_| Unanswered::Failed)?;
        // SAFETY: a plain call on a range we hold.
        let start = unsafe { range.start_marker() };
        match self.about("AXUIElementForTextMarker", &start) {
            Ok(element) => match element.downcast::<AXUIElement>() {
                Ok(element) => Ok(Some(self.found(element))),
                Err(_) => Err(Unanswered::Failed),
            },
            Err(error) => unanswered(error),
        }
    }

    fn search(&self, key: &str, words: Option<&str>, most: usize) -> Answer<Vec<Handle>> {
        let key = CFString::from_str(key);
        let forward = CFString::from_static_str("AXDirectionNext");
        let most = CFNumber::new_i64(most as i64);
        let no = CFBoolean::new(false);
        let words = words.map(CFString::from_str);
        let mut asked: Vec<(&str, &CFType)> = vec![
            ("AXSearchKey", &key),
            ("AXDirection", &forward),
            ("AXResultsLimit", &most),
            ("AXVisibleOnly", no),
            ("AXImmediateDescendantsOnly", no),
        ];
        asked.extend(words.iter().map(|words| ("AXSearchText", &***words as &CFType)));
        let (names, values): (Vec<_>, Vec<_>) = asked.into_iter().unzip();
        let names: Vec<_> = names.into_iter().map(CFString::from_str).collect();
        let names: Vec<&CFString> = names.iter().map(|name| &**name).collect();
        let search = CFDictionary::from_slices(&names, &values);
        let found = match self.about("AXUIElementsForSearchPredicate", search.as_opaque()) {
            // An answer of another kind is that of a browser that cannot.
            Ok(found) => found,
            Err(AXError::ParameterizedAttributeUnsupported | AXError::IllegalArgument) => return Ok(None),
            Err(error) => return unanswered(error),
        };
        match self.answer(&found) {
            Ok(Some(Attribute::Elements(found))) => Ok(Some(found)),
            _ => Ok(None),
        }
    }

    fn is(&self, other: &dyn Element) -> bool {
        node(other).is_some_and(|other| *self.element == *other.element)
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

#[cfg(test)]
mod tests {
    use std::thread;

    use objc2_core_foundation::kCFNull;

    use super::*;

    #[test]
    fn what_an_element_does_not_have_is_told_from_what_its_app_did_not_say() {
        let node = Node::app(0);
        // SAFETY: a value of the system.
        let nothing = unsafe { kCFNull }.unwrap();
        assert!(matches!(node.answer(nothing), Ok(None)));
        let said = |error: AXError| node.answer(&wrapped(AXValueType::AXError, error).unwrap());
        assert!(matches!(said(AXError::NoValue), Ok(None)));
        assert!(matches!(said(AXError::AttributeUnsupported), Ok(None)));
        assert!(matches!(said(AXError::APIDisabled), Err(Unanswered::NotAllowed)));
        assert!(matches!(said(AXError::CannotComplete), Err(Unanswered::NoReply)));
        assert!(matches!(said(AXError::InvalidUIElement), Err(Unanswered::Failed)));
    }

    /// Measured on macOS 27: a press that opens an alert is answered with this
    /// after a second and a half, and a second press then gets through as well.
    #[test]
    fn what_an_app_did_not_answer_in_time_is_not_told_to_it_again() {
        assert!(is_done(AXError::CannotComplete) && is_done(AXError::Success));
        for no in [
            AXError::ActionUnsupported,
            AXError::AttributeUnsupported,
            AXError::InvalidUIElement,
            AXError::APIDisabled,
            AXError::Failure,
        ] {
            assert!(!is_done(no), "{no:?}");
        }
    }

    /// The hands pressed the icon of Freefall itself: its menu closed in their
    /// thread, and AppKit ended the program.
    #[test]
    fn only_the_main_thread_tells_this_program_to_do_something() {
        let own = std::process::id() as i32;
        assert!(!may_tell(own, false));
        assert!(may_tell(own, true));
        assert!(may_tell(own + 1, false));
        // Also when all tests run on the main thread, one after the other.
        let elsewhere = |pid| thread::spawn(move || Node::app(pid).may_be_told()).join().unwrap();
        assert!(!elsewhere(own) && elsewhere(own + 1));
    }

    #[test]
    fn a_list_that_cannot_be_read_whole_is_no_list() {
        let node = Node::app(0);
        let element: &CFType = &node.element;
        let word: &CFType = &CFString::from_static_str("AXButton");
        let list = |values: &[&CFType]| node.answer(CFArray::from_objects(values).as_opaque());
        assert!(matches!(list(&[element, element]), Ok(Some(Attribute::Elements(all))) if all.len() == 2));
        assert!(matches!(list(&[]), Ok(Some(Attribute::Elements(all))) if all.is_empty()));
        assert!(matches!(list(&[element, word]), Err(Unanswered::Failed)));
    }
}
