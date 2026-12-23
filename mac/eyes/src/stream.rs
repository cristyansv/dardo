//! ScreenCaptureKit as the camera.

mod sample;
mod start;

use std::process;
use std::sync::mpsc::{Sender, sync_channel};
use std::time::{Duration, Instant};

use block2::{DynBlock, RcBlock};
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, kCGColorSpaceSRGB, kCGDisplayStreamYCbCrMatrix_ITU_R_601_4};
use objc2_core_media::{CMSampleBuffer, CMTime, CMTimeFlags};
use objc2_foundation::{NSArray, NSError, NSObject};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate,
    SCStreamErrorCode, SCStreamErrorDomain, SCStreamOutput, SCStreamOutputType, SCWindow,
};

use crate::audience::End;
use crate::camera::{Camera, Live, Refused};
use crate::plan::{Subject, View};
use crate::watcher::Event;
pub(crate) use sample::Buffer;
use start::{Starts, Wanted};

/// How long the system may take for what it is told.
const PATIENCE: Duration = Duration::from_secs(5);
/// Pictures the stream can have out at once: one that is looked at, one that
/// waits for that, and one that it paints.
const DEPTH: isize = 3;
/// Pictures a second at most. They come only when something changes, and who
/// gets them decides which ones count.
const PACE: i32 = 30;

pub(crate) struct Stream {
    events: Sender<Event<Buffer>>,
    running: Option<Running>,
}

struct Running {
    stream: Retained<SCStream>,
    filter: Filter,
    configuration: Retained<SCStreamConfiguration>,
    /// `None`: a change failed, and it may show anything.
    shows: Option<View>,
    /// `None`: it ends.
    wanted: Option<Wanted>,
    /// Nowhere does it say that the stream keeps them itself.
    _called: (Retained<Output>, DispatchRetained<DispatchQueue>),
}

impl Stream {
    pub fn new(events: Sender<Event<Buffer>>) -> Stream {
        Stream { events, running: None }
    }

    fn start(&self, view: &View) -> Result<Running, Refused> {
        let filter = Filter::of(view)?;
        let configuration = configuration(view);
        let (starts, wanted) = start::start();
        let output = Output::new(self.events.clone(), starts.clone());
        let queue = DispatchQueue::new("dardo.eyes", None);
        let delegate = ProtocolObject::from_ref(&*output);
        // SAFETY: the output can be called on any thread.
        let stream = unsafe {
            let stream = SCStream::alloc();
            SCStream::initWithFilter_configuration_delegate(stream, &filter.filter, &configuration, Some(delegate))
        };
        let (output_of, kind) = (ProtocolObject::from_ref(&*output), SCStreamOutputType::Screen);
        // SAFETY: as above, and nobody else uses the queue.
        let added = unsafe { stream.addStreamOutput_type_sampleHandlerQueue_error(output_of, kind, Some(&queue)) };
        added.map_err(|error| refused(&error))?;
        let starting = stream.clone();
        let answered = RcBlock::new(move |error: *mut NSError| {
            if starts.is_answered(said(error)) {
                // SAFETY: nobody else has it any more.
                unsafe { starting.stopCaptureWithCompletionHandler(None) };
            }
        });
        // SAFETY: the block takes what the call hands to it, on any thread.
        unsafe { stream.startCaptureWithCompletionHandler(Some(&answered)) };
        let runs = wanted.wait(PATIENCE);
        let running = Running {
            stream,
            filter,
            configuration,
            shows: Some(view.clone()),
            wanted: Some(wanted),
            _called: (output, queue),
        };
        runs.map(|()| running)
    }
}

impl Camera for Stream {
    type Pixels = Buffer;

    fn show(&mut self, view: &View) -> Result<Live, Refused> {
        let Some(running) = &mut self.running else {
            // The first picture can come before the call that starts it ends.
            let since = Instant::now();
            let running = self.start(view)?;
            let hides_us = running.filter.hides_us;
            self.running = Some(running);
            return Ok(Live { since, hides_us });
        };
        running.change(view)?;
        Ok(Live {
            since: Instant::now(),
            hides_us: running.filter.hides_us,
        })
    }

    fn snap(&mut self, now: Instant) {
        let Some(running) = &self.running else { return };
        let events = self.events.clone();
        let done = RcBlock::new(move |sample: *mut CMSampleBuffer, _: *mut NSError| {
            // SAFETY: a sample, or null when it failed.
            let pixels = unsafe { sample.as_ref() }.and_then(Buffer::of);
            let _ = events.send(Event::Snapshot { pixels, asked: now });
        });
        // SAFETY: the block can be called on any thread.
        unsafe {
            SCScreenshotManager::captureSampleBufferWithFilter_configuration_completionHandler(
                &running.filter.filter,
                &running.configuration,
                Some(&done),
            );
        }
    }
}

impl Running {
    fn change(&mut self, view: &View) -> Result<(), Refused> {
        let before = self.shows.take();
        let is_of_the_same = before.is_some_and(|before| before.of == view.of && before.display == view.display);
        if !is_of_the_same || !self.filter.hides_us {
            let filter = Filter::of(view)?;
            // SAFETY: the block takes what the call hands to it.
            finish(|done| unsafe {
                self.stream
                    .updateContentFilter_completionHandler(&filter.filter, Some(done));
            })?;
            self.filter = filter;
        }
        let configuration = configuration(view);
        // SAFETY: as above.
        finish(|done| unsafe {
            self.stream
                .updateConfiguration_completionHandler(&configuration, Some(done));
        })?;
        self.configuration = configuration;
        self.shows = Some(view.clone());
        Ok(())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // One that has not started yet refuses to stop.
        self.wanted = None;
        // SAFETY: the block takes what the call hands to it.
        let _ = finish(|done| unsafe { self.stream.stopCaptureWithCompletionHandler(Some(done)) });
    }
}

struct Filter {
    filter: Retained<SCContentFilter>,
    /// It leaves out Dardo's windows, also those that open later.
    hides_us: bool,
}

impl Filter {
    fn of(view: &View) -> Result<Filter, Refused> {
        let there = content()?;
        // SAFETY: these only read what there was a moment ago.
        let (displays, apps, windows) = unsafe { (there.displays(), there.applications(), there.windows()) };
        let id = view.display.id;
        // SAFETY: as above.
        let display = displays.iter().find(|display| unsafe { display.displayID() } == id);
        let display = display.ok_or(Refused::Gone)?;
        // SAFETY: as above.
        let app = |pid| apps.iter().find(|app| unsafe { app.processID() } == pid);
        let new = SCContentFilter::alloc();
        match &view.of {
            Subject::App(pid) => {
                let only = NSArray::from_retained_slice(&[app(*pid).ok_or(Refused::Gone)?]);
                let but = NSArray::new();
                // SAFETY: all of it comes from the same list.
                let filter = unsafe {
                    SCContentFilter::initWithDisplay_includingApplications_exceptingWindows(new, &display, &only, &but)
                };
                Ok(Filter { filter, hides_us: true })
            }
            Subject::Screen { but_show } => {
                let us: Vec<_> = app(process::id() as i32).into_iter().collect();
                // SAFETY: as above.
                let is_shown = |window: &SCWindow| but_show.contains(&unsafe { window.windowID() });
                let shown: Vec<_> = windows.iter().filter(|window| is_shown(window)).collect();
                let (all_but, shown) = (NSArray::from_retained_slice(&us), NSArray::from_retained_slice(&shown));
                // SAFETY: as above.
                let filter = unsafe {
                    SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                        new, &display, &all_but, &shown,
                    )
                };
                Ok(Filter {
                    filter,
                    hides_us: !us.is_empty(),
                })
            }
        }
    }
}

/// The displays, apps and windows there are, also those that show nothing.
fn content() -> Result<Retained<SCShareableContent>, Refused> {
    let (told, answer) = sync_channel(1);
    let done = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        // SAFETY: one of the two, and null for the other.
        let (content, error) = unsafe { (Retained::retain(content), error.as_ref()) };
        let content = content.map(List).ok_or_else(|| error.map_or(Refused::Failed, refused));
        let _ = told.send(content);
    });
    // SAFETY: the block can be called on any thread.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            false, false, &done,
        );
    }
    let content = answer.recv_timeout(PATIENCE).unwrap_or(Err(Refused::Failed))?;
    Ok(content.0)
}

struct List(Retained<SCShareableContent>);

// SAFETY: a list that was made for whoever asked, and does not change: the
// thread that brings it lets go of it.
unsafe impl Send for List {}

fn configuration(view: &View) -> Retained<SCStreamConfiguration> {
    let (picture, display) = (view.mapping, view.display.area);
    // SAFETY: setters of numbers and of names of the system.
    unsafe {
        let configuration = SCStreamConfiguration::new();
        configuration.setWidth(picture.width as usize);
        configuration.setHeight(picture.height as usize);
        // After rounding to whole blocks, the mapping and its masks still
        // span the entire picture. Leave no padding at the edges.
        configuration.setPreservesAspectRatio(false);
        if view.is_cropped() {
            let corner = CGPoint::new(picture.area.x - display.x, picture.area.y - display.y);
            configuration.setSourceRect(CGRect::new(corner, CGSize::new(picture.area.w, picture.area.h)));
        }
        configuration.setMinimumFrameInterval(CMTime {
            value: 1,
            timescale: PACE,
            flags: CMTimeFlags::Valid,
            epoch: 0,
        });
        // The colours of a JPEG, so that nothing has to be converted.
        configuration.setPixelFormat(sample::FORMAT);
        configuration.setColorMatrix(kCGDisplayStreamYCbCrMatrix_ITU_R_601_4);
        configuration.setColorSpaceName(kCGColorSpaceSRGB);
        configuration.setShowsCursor(true);
        configuration.setQueueDepth(DEPTH);
        configuration
    }
}

/// Waits until the system has done something.
fn finish(call: impl FnOnce(&DynBlock<dyn Fn(*mut NSError)>)) -> Result<(), Refused> {
    let (told, answer) = sync_channel(1);
    let done = RcBlock::new(move |error| {
        let _ = told.send(said(error));
    });
    call(&done);
    answer.recv_timeout(PATIENCE).unwrap_or(Err(Refused::Failed))
}

fn said(error: *mut NSError) -> Result<(), Refused> {
    // SAFETY: an error, or null when all went well.
    let error = unsafe { error.as_ref() };
    error.map_or(Ok(()), |error| Err(refused(error)))
}

fn ended(error: &NSError) -> End {
    // Whoever stopped it from the menu bar does not want another one.
    let by_the_user = [SCStreamErrorCode::UserStopped, SCStreamErrorCode::UserDeclined];
    let again = !by_the_user.iter().any(|code| has_code(error, *code));
    End::lost(format!("capture stopped: {}", error.localizedDescription()), again)
}

fn refused(error: &NSError) -> Refused {
    // Asked only once something failed: it can say no while it works.
    match has_code(error, SCStreamErrorCode::UserDeclined) || !CGPreflightScreenCaptureAccess() {
        true => Refused::NotAllowed,
        false => Refused::Failed,
    }
}

fn has_code(error: &NSError, code: SCStreamErrorCode) -> bool {
    // SAFETY: a name of the system, there for as long as the program runs.
    let domain = unsafe { SCStreamErrorDomain };
    error.code() == code.0 && error.domain().isEqualToString(domain)
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses.
    #[unsafe(super(NSObject))]
    #[ivars = (Sender<Event<Buffer>>, Starts)]
    struct Output;

    unsafe impl NSObjectProtocol for Output {}

    unsafe impl SCStreamOutput for Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn brings(&self, _: &SCStream, sample: &CMSampleBuffer, _: SCStreamOutputType) {
            let (events, starts) = self.ivars();
            if let Some(event) = sample::event(sample) {
                starts.brings_a_picture();
                let _ = events.send(event);
            }
        }
    }

    unsafe impl SCStreamDelegate for Output {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _: &SCStream, error: &NSError) {
            let _ = self.ivars().0.send(Event::Ended(ended(error)));
        }
    }
);

impl Output {
    fn new(events: Sender<Event<Buffer>>, starts: Starts) -> Retained<Output> {
        let output = Output::alloc().set_ivars((events, starts));
        // SAFETY: NSObject's `init` takes nothing.
        unsafe { msg_send![super(output), init] }
    }
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use dardo_system::{Display, Rect};
    use objc2_foundation::ns_string;

    use super::*;

    const DISPLAY: Display = Display {
        id: 2,
        area: Rect::new(-1920.0, 100.0, 1920.0, 1080.0),
        scale: 1.0,
    };

    #[test]
    fn the_stream_scales_and_crops_by_itself() {
        let set = |view: &View| {
            let is = configuration(view);
            // SAFETY: getters.
            unsafe {
                assert!(!is.preservesAspectRatio(), "the picture must fill the mapping");
                let rect = is.sourceRect();
                let crop = [rect.origin.x, rect.origin.y, rect.size.width, rect.size.height];
                ([is.width(), is.height()], crop, is.minimumFrameInterval())
            }
        };
        let (size, whole, pause) = set(&View::of_screen(DISPLAY, [].into(), 1280));
        assert_eq!(size, [1280, 720]);
        assert_eq!((pause.value, pause.timescale), (1, PACE));
        let window = Rect::new(-1000.0, 200.0, 384.0, 184.0);
        let view = View::of_app(42, &[window], DISPLAY, 200).unwrap();
        let (size, crop, _) = set(&view);
        assert_eq!(
            (size, crop),
            ([200, 100], [912.0, 92.0, 400.0, 200.0]),
            "from its corner"
        );
        assert_ne!(whole, crop);
    }

    #[test]
    fn whoever_asks_waits_for_what_the_system_says() {
        // SAFETY: a name of the system, and no notes.
        let error = unsafe {
            NSError::errorWithDomain_code_userInfo(SCStreamErrorDomain, SCStreamErrorCode::UserDeclined.0, None)
        };
        let says = |error: *mut NSError| finish(|done| done.call((error,)));
        assert_eq!(says(ptr::null_mut()), Ok(()));
        assert_eq!(says(Retained::as_ptr(&error).cast_mut()), Err(Refused::NotAllowed));
    }

    #[test]
    fn a_stream_that_the_user_stopped_does_not_come_back() {
        let ended = |code: SCStreamErrorCode| {
            // SAFETY: a name of the system, and no notes.
            let error = unsafe { NSError::errorWithDomain_code_userInfo(SCStreamErrorDomain, code.0, None) };
            match ended(&error) {
                End::Lost { why, again } if why.starts_with("capture stopped: ") => again,
                end => panic!("{end:?}"),
            }
        };
        assert!(!ended(SCStreamErrorCode::UserStopped));
        assert!(!ended(SCStreamErrorCode::UserDeclined));
        assert!(ended(SCStreamErrorCode::SystemStoppedStream));
    }

    #[test]
    fn a_missing_permission_is_told_from_other_errors() {
        // SAFETY: a name of the system, and no notes.
        let error = |code: SCStreamErrorCode| unsafe {
            NSError::errorWithDomain_code_userInfo(SCStreamErrorDomain, code.0, None)
        };
        assert_eq!(refused(&error(SCStreamErrorCode::UserDeclined)), Refused::NotAllowed);
        assert!(has_code(&error(SCStreamErrorCode(-1)), SCStreamErrorCode(-1)));
        let elsewhere = NSError::new(SCStreamErrorCode::UserDeclined.0, ns_string!("NSCocoaErrorDomain"));
        assert!(
            !has_code(&elsewhere, SCStreamErrorCode::UserDeclined),
            "the same number of another part"
        );
    }
}
