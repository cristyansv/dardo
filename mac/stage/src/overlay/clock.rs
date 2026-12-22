//! When the next frame is due. Nothing runs while nothing changes.

use std::cell::RefCell;
use std::time::Instant;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSScreen;
use objc2_foundation::{NSNumber, NSRunLoop, NSRunLoopCommonModes, NSTimer, ns_string};
use objc2_quartz_core::{CADisplayLink, CAFrameRateRange};

use super::call::Call;

/// As many as the display has: letters that come in and a flight last for a
/// moment only.
const FRAMES: CAFrameRateRange = CAFrameRateRange {
    minimum: 60.0,
    maximum: 120.0,
    preferred: 120.0,
};

pub(super) struct Clock {
    marker: MainThreadMarker,
    call: Retained<Call>,
    /// Of which display, and stopped while nothing moves.
    link: RefCell<Option<(u32, Retained<CADisplayLink>)>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
}

impl Clock {
    pub fn new(marker: MainThreadMarker, tick: impl Fn() + 'static) -> Clock {
        Clock {
            marker,
            call: Call::new(marker, tick),
            link: RefCell::new(None),
            timer: RefCell::new(None),
        }
    }

    /// Whether the next frame of the display is one here too.
    pub fn runs(&self) -> bool {
        self.link.borrow().as_ref().is_some_and(|(_, link)| !link.isPaused())
    }

    /// With each frame of a display from now on.
    pub fn run(&self, display: u32) {
        self.wait_no_more();
        let mut link = self.link.borrow_mut();
        if link.as_ref().is_none_or(|(of, _)| *of != display) {
            let new = self.link_of(display).map(|link| (display, link));
            if let Some((_, old)) = std::mem::replace(&mut *link, new) {
                old.invalidate();
            }
        }
        if let Some((_, link)) = &*link
            && link.isPaused()
        {
            link.setPaused(false);
        }
    }

    /// Once, at that moment.
    pub fn wait(&self, until: Instant, now: Instant) {
        self.stop();
        let wait = until.saturating_duration_since(now).as_secs_f64();
        // SAFETY: the target has this method, and the mode is a constant.
        let timer = unsafe {
            let timer = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                wait,
                &self.call,
                Call::method(),
                None,
                false,
            );
            NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
            timer
        };
        *self.timer.borrow_mut() = Some(timer);
    }

    pub fn stop(&self) {
        self.wait_no_more();
        if let Some((_, link)) = &*self.link.borrow() {
            link.setPaused(true);
        }
    }

    fn wait_no_more(&self) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
    }

    /// The displays are others: the frames of the old ones may never come.
    pub fn renew(&self) {
        self.stop();
        if let Some((_, link)) = self.link.take() {
            link.invalidate();
        }
    }

    /// `None`: there is no such display any more. Whoever tells of that wakes
    /// this too.
    fn link_of(&self, display: u32) -> Option<Retained<CADisplayLink>> {
        let screens = NSScreen::screens(self.marker);
        let screen = screens.iter().find(|screen| id(screen) == Some(display))?;
        // SAFETY: the target has this method, and the mode is a constant.
        let link = unsafe {
            let link = screen.displayLinkWithTarget_selector(&self.call, Call::method());
            link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes);
            link
        };
        link.setPreferredFrameRateRange(FRAMES);
        Some(link)
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        self.renew();
    }
}

fn id(screen: &NSScreen) -> Option<u32> {
    let number = screen.deviceDescription().objectForKey(ns_string!("NSScreenNumber"))?;
    Some(number.downcast_ref::<NSNumber>()?.unsignedIntValue())
}
