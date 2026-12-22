//! Hears the user's mouse and keyboard, whatever app they are for, and
//! never touches what it hears.

use std::cell::{OnceCell, RefCell};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use freefall_system::{EVENT_TAG, Point};
use objc2_core_foundation::{CFMachPort, CFRetained, CFRunLoop, kCFRunLoopCommonModes};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy,
    CGEventType,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::brake::Brake;
use crate::takeover::{Arbiter, Tolerance, Touch, Verdict};
use crate::twice::{ControlTwice, Twice};

const ESCAPE: i64 = 53;

const HEARD: [CGEventType; 10] = [
    CGEventType::KeyDown,
    CGEventType::FlagsChanged,
    CGEventType::LeftMouseDown,
    CGEventType::RightMouseDown,
    CGEventType::OtherMouseDown,
    CGEventType::LeftMouseDragged,
    CGEventType::RightMouseDragged,
    CGEventType::OtherMouseDragged,
    CGEventType::ScrollWheel,
    CGEventType::MouseMoved,
];

/// Which modifiers are down, and nothing about which side of the keyboard.
const MODIFIERS: u64 = CGEventFlags::MaskAlphaShift.0
    | CGEventFlags::MaskShift.0
    | CGEventFlags::MaskControl.0
    | CGEventFlags::MaskAlternate.0
    | CGEventFlags::MaskCommand.0
    | CGEventFlags::MaskSecondaryFn.0;

/// What the session hears of it. The hands have stopped by then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takeover {
    /// The Esc key, each time: whatever is said or shown goes.
    Escape,
    Interrupt,
    StopAll,
    /// Control, for the second time in a row. This alone stops nothing.
    Control(Twice),
}

/// Listens from its own thread until it is dropped.
pub struct Tap {
    heeded: Arc<Heeded>,
    run_loop: RunLoop,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Heeded {
    busy: AtomicBool,
    tolerance: Mutex<Tolerance>,
}

struct RunLoop(CFRetained<CFRunLoop>);

// SAFETY: a run loop may be stopped from any thread, and nothing else is done
// with this one.
unsafe impl Send for RunLoop {}

impl Tap {
    /// `brake`: of the hands. It is pulled before anybody hears of it.
    pub fn start(brake: Brake) -> Result<(Tap, UnboundedReceiver<Takeover>), &'static str> {
        const REFUSED: &str = "cannot hear the mouse and the keyboard (allow Accessibility or Input Monitoring)";
        let heeded = Arc::new(Heeded::default());
        let (told, takeovers) = unbounded_channel();
        let (started, start) = mpsc::channel();
        let ear = heeded.clone();
        let listen = move || {
            let ears = Ears {
                heeded: ear,
                brake,
                told,
                since: Instant::now(),
                arbiter: RefCell::default(),
                control: RefCell::default(),
                port: OnceCell::new(),
            };
            let run_loop = ears.open();
            let is_open = run_loop.is_some();
            let _ = started.send(run_loop);
            if is_open {
                CFRunLoop::run();
                ears.close();
            }
        };
        let thread = thread::Builder::new().name("takeover".into()).spawn(listen);
        let thread = thread.map_err(|_| REFUSED)?;
        let run_loop = start.recv().ok().flatten().ok_or(REFUSED)?;
        let tap = Tap {
            heeded,
            run_loop,
            thread: Some(thread),
        };
        Ok((tap, takeovers))
    }

    /// Whether there is something now that the user can interrupt.
    pub fn heed(&self, busy: bool) {
        self.heeded.busy.store(busy, Ordering::Relaxed);
    }

    pub fn tolerate(&self, tolerance: Tolerance) {
        *self.heeded.tolerance.lock().unwrap_or_else(PoisonError::into_inner) = tolerance;
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.run_loop.0.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// On the thread of the tap.
struct Ears {
    heeded: Arc<Heeded>,
    brake: Brake,
    told: UnboundedSender<Takeover>,
    since: Instant,
    arbiter: RefCell<Arbiter>,
    control: RefCell<ControlTwice>,
    port: OnceCell<CFRetained<CFMachPort>>,
}

impl Ears {
    fn open(&self) -> Option<RunLoop> {
        let mask = HEARD.iter().fold(0, |mask, kind| mask | 1 << kind.0);
        // SAFETY: `self` stays where it is until the run loop of this thread
        // ends, and with it the calls.
        let port = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::HeadInsertEventTap,
                CGEventTapOptions::ListenOnly,
                mask,
                Some(hear),
                std::ptr::from_ref(self).cast_mut().cast(),
            )
        }?;
        let source = CFMachPort::new_run_loop_source(None, Some(&port), 0)?;
        let run_loop = CFRunLoop::current()?;
        // SAFETY: a name of the system, there for as long as the program runs.
        run_loop.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        CGEvent::tap_enable(&port, true);
        self.port.set(port).ok()?;
        Some(RunLoop(run_loop))
    }

    fn close(&self) {
        if let Some(port) = self.port.get() {
            CGEvent::tap_enable(port, false);
            port.invalidate();
        }
    }

    fn hear(&self, kind: CGEventType, event: &CGEvent) {
        if matches!(
            kind,
            CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
        ) {
            // The Mac gives up on a tap that was slow once.
            if let Some(port) = self.port.get() {
                CGEvent::tap_enable(port, true);
            }
            return;
        }
        let Some(touch) = touch(kind, event) else { return };
        let at = self.since.elapsed().as_secs_f64();
        let busy = self.heeded.busy.load(Ordering::Relaxed);
        let tolerance = *self.heeded.tolerance.lock().unwrap_or_else(PoisonError::into_inner);
        let verdict = self.arbiter.borrow_mut().observe(touch, at, busy, tolerance);
        if verdict != Verdict::Nothing {
            self.brake.pull();
        }
        let escape = (touch == Touch::Escape).then_some(Takeover::Escape);
        let takeover = match verdict {
            Verdict::Nothing => None,
            Verdict::Interrupt => Some(Takeover::Interrupt),
            Verdict::StopAll => Some(Takeover::StopAll),
        };
        let control = self.control.borrow_mut().observe(touch, at).map(Takeover::Control);
        for told in escape.into_iter().chain(takeover).chain(control) {
            let _ = self.told.send(told);
        }
    }
}

/// `None`: ours, or nothing that counts.
fn touch(kind: CGEventType, event: &CGEvent) -> Option<Touch> {
    let event = Some(event);
    let field = |field| CGEvent::integer_value_field(event, field);
    if field(CGEventField::EventSourceUserData) == EVENT_TAG {
        return None;
    }
    match kind {
        CGEventType::KeyDown => match field(CGEventField::KeyboardEventKeycode) {
            // For as long as it is held, it is pressed once.
            ESCAPE => (field(CGEventField::KeyboardEventAutorepeat) == 0).then_some(Touch::Escape),
            _ => Some(Touch::Key),
        },
        CGEventType::FlagsChanged => Some(Touch::Modifiers(CGEvent::flags(event).0 & MODIFIERS)),
        CGEventType::MouseMoved => {
            let at = CGEvent::location(event);
            Some(Touch::Motion(Point::new(at.x, at.y)))
        }
        kind if HEARD.contains(&kind) => Some(Touch::Mouse),
        _ => None,
    }
}

unsafe extern "C-unwind" fn hear(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    ears: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: the tap was opened with it, and it outlives the run loop that
    // makes these calls.
    let ears = unsafe { &*ears.cast::<Ears>() };
    // SAFETY: the event is there for as long as this call.
    ears.hear(kind, unsafe { event.as_ref() });
    event.as_ptr()
}

#[cfg(test)]
mod tests {
    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::CGMouseButton;

    use super::*;

    fn key(code: u16) -> CFRetained<CGEvent> {
        CGEvent::new_keyboard_event(None, code, true).unwrap()
    }

    fn mouse(kind: CGEventType) -> CFRetained<CGEvent> {
        let at = CGPoint { x: 10.0, y: 20.0 };
        CGEvent::new_mouse_event(None, kind, at, CGMouseButton::Left).unwrap()
    }

    #[test]
    fn an_event_is_reduced_to_what_counts() {
        assert_eq!(touch(CGEventType::KeyDown, &key(53)), Some(Touch::Escape));
        assert_eq!(touch(CGEventType::KeyDown, &key(0)), Some(Touch::Key));
        let (press, moved) = (CGEventType::LeftMouseDown, CGEventType::MouseMoved);
        assert_eq!(touch(press, &mouse(press)), Some(Touch::Mouse));
        assert_eq!(touch(moved, &mouse(moved)), Some(Touch::Motion(Point::new(10.0, 20.0))));
        assert_eq!(touch(CGEventType::KeyUp, &key(0)), None);
        let shift = key(56);
        // As a keyboard remapper sends it: the left one, and not coalesced.
        CGEvent::set_flags(Some(&shift), CGEventFlags(CGEventFlags::MaskShift.0 | 0x102));
        let held = Touch::Modifiers(CGEventFlags::MaskShift.0);
        assert_eq!(touch(CGEventType::FlagsChanged, &shift), Some(held));
    }

    #[test]
    fn esc_that_is_held_is_pressed_once() {
        let repeated = |code: u16| {
            let again = key(code);
            CGEvent::set_integer_value_field(Some(&again), CGEventField::KeyboardEventAutorepeat, 1);
            touch(CGEventType::KeyDown, &again)
        };
        assert_eq!((repeated(53), repeated(0)), (None, Some(Touch::Key)));
    }

    #[test]
    fn ours_are_nobodys_hand() {
        let ours = key(53);
        CGEvent::set_integer_value_field(Some(&ours), CGEventField::EventSourceUserData, EVENT_TAG);
        assert_eq!(touch(CGEventType::KeyDown, &ours), None);
    }

    #[test]
    fn the_hands_have_stopped_when_the_session_hears_of_it() {
        let (told, mut takeovers) = unbounded_channel();
        let brake = Brake::default();
        let ears = Ears {
            heeded: Arc::default(),
            brake: brake.clone(),
            told,
            since: Instant::now(),
            arbiter: RefCell::default(),
            control: RefCell::default(),
            port: OnceCell::new(),
        };
        let ticket = brake.ticket();
        ears.hear(CGEventType::KeyDown, &key(0));
        assert!(ticket.holds() && takeovers.try_recv().is_err(), "nothing to interrupt");
        ears.hear(CGEventType::KeyDown, &key(53));
        assert_eq!(takeovers.try_recv(), Ok(Takeover::Escape));
        assert!(ticket.holds());
        ears.heeded.busy.store(true, Ordering::Relaxed);
        ears.hear(CGEventType::KeyDown, &key(0));
        assert_eq!(takeovers.try_recv(), Ok(Takeover::Interrupt));
        assert!(!ticket.holds());
        let ticket = brake.ticket();
        ears.hear(CGEventType::KeyDown, &key(53));
        assert_eq!(
            [takeovers.try_recv(), takeovers.try_recv()],
            [Ok(Takeover::Escape), Ok(Takeover::StopAll)]
        );
        assert!(!ticket.holds());

        ears.heeded.busy.store(false, Ordering::Relaxed);
        let ticket = brake.ticket();
        let control = key(59);
        for flags in [CGEventFlags::MaskControl, CGEventFlags(0), CGEventFlags::MaskControl] {
            CGEvent::set_flags(Some(&control), flags);
            ears.hear(CGEventType::FlagsChanged, &control);
        }
        assert_eq!(takeovers.try_recv(), Ok(Takeover::Control(Twice::Down)));
        assert!(ticket.holds());
    }
}
