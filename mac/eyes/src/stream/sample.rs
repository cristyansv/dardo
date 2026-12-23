//! What ScreenCaptureKit hands out: pixels, when they were on the screen, and
//! whether they are new.

use std::slice;
use std::time::{Duration, Instant};

use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    CVGetCurrentHostTime, CVGetHostClockFrequency, CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane,
    CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane,
    CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth, CVPixelBufferGetWidthOfPlane, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
    kCVReturnSuccess,
};
use objc2_foundation::NSString;
use objc2_screen_capture_kit::{SCFrameStatus, SCStreamFrameInfoDisplayTime, SCStreamFrameInfoStatus};

use crate::camera::Pixels;
use crate::pixels::{Plane, Planes};
use crate::watcher::Event;

/// How bright the pixels are, and apart from that their colours: what
/// [`Planes`] holds.
pub(super) const FORMAT: u32 = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange;

pub(crate) struct Buffer(CFRetained<CVPixelBuffer>);

// SAFETY: CoreVideo's buffers are counted, locked and read from any thread,
// and nobody writes into one that the stream has handed out.
unsafe impl Send for Buffer {}

impl Buffer {
    pub fn of(sample: &CMSampleBuffer) -> Option<Buffer> {
        // SAFETY: it takes nothing but the sample.
        unsafe { sample.image_buffer() }.map(Buffer)
    }
}

impl Pixels for Buffer {
    fn read<T>(&self, read: impl FnOnce(Planes) -> T) -> Option<T> {
        let buffer = &*self.0;
        if CVPixelBufferGetPixelFormatType(buffer) != FORMAT {
            return None;
        }
        let _locked = Locked::new(buffer)?;
        let plane = |index, bytes_of_one: usize| {
            let start: *const u8 = CVPixelBufferGetBaseAddressOfPlane(buffer, index).cast_const().cast();
            let stride = CVPixelBufferGetBytesPerRowOfPlane(buffer, index);
            let rows = CVPixelBufferGetHeightOfPlane(buffer, index);
            let row = CVPixelBufferGetWidthOfPlane(buffer, index) * bytes_of_one;
            if start.is_null() || rows == 0 || row > stride {
                return None;
            }
            // SAFETY: a plane has that many rows, each one `stride` after the
            // one before, and it stays where it is while it is locked.
            let bytes = unsafe { slice::from_raw_parts(start, (rows - 1) * stride + row) };
            Some(Plane { bytes, stride })
        };
        Some(read(Planes {
            width: CVPixelBufferGetWidth(buffer),
            height: CVPixelBufferGetHeight(buffer),
            light: plane(0, 1)?,
            colours: plane(1, 2)?,
        }))
    }
}

struct Locked<'a>(&'a CVPixelBuffer);

impl Locked<'_> {
    fn new(buffer: &CVPixelBuffer) -> Option<Locked<'_>> {
        // SAFETY: it is unlocked in the same way, once.
        let locked = unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) };
        (locked == kCVReturnSuccess).then_some(Locked(buffer))
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // SAFETY: it was locked like this.
        unsafe { CVPixelBufferUnlockBaseAddress(self.0, CVPixelBufferLockFlags::ReadOnly) };
    }
}

/// `None`: it says nothing that can be relied on.
pub(super) fn event(sample: &CMSampleBuffer) -> Option<Event<Buffer>> {
    let about = About::of(sample);
    let is_new = match about.status.unwrap_or(SCFrameStatus::Complete) {
        SCFrameStatus::Started | SCFrameStatus::Complete => true,
        SCFrameStatus::Idle => false,
        _ => return Some(Event::Blank),
    };
    Some(Event::Picture {
        pixels: Buffer::of(sample)?,
        at: about.shown?,
        is_new,
    })
}

/// What is written on a sample.
#[derive(Default)]
struct About {
    status: Option<SCFrameStatus>,
    shown: Option<Instant>,
}

impl About {
    fn of(sample: &CMSampleBuffer) -> About {
        // SAFETY: it makes nothing that is not there.
        let notes = unsafe { sample.sample_attachments_array(false) };
        // SAFETY: it is documented as an array of dictionaries by name.
        let notes = notes.map(|notes| unsafe { notes.cast_unchecked::<CFDictionary<CFString, CFType>>() }.to_vec());
        let Some(notes) = notes.and_then(|notes| notes.into_iter().next()) else {
            return About::default();
        };
        let number = |name: &NSString| notes.get(name.as_ref())?.downcast::<CFNumber>().ok()?.as_i64();
        // SAFETY: names of the system, there for as long as the program runs.
        let (status, shown) = unsafe { (SCStreamFrameInfoStatus, SCStreamFrameInfoDisplayTime) };
        About {
            status: number(status).map(|status| SCFrameStatus(status as isize)),
            shown: number(shown).map(|ticks| moment(ticks as u64)),
        }
    }
}

/// From the ticks of the machine, which `Instant` counts too.
fn moment(ticks: u64) -> Instant {
    let ago = CVGetCurrentHostTime().saturating_sub(ticks) as f64 / CVGetHostClockFrequency();
    let now = Instant::now();
    now.checked_sub(Duration::from_secs_f64(ago)).unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use std::ptr::{self, NonNull};
    use std::sync::mpsc::channel;

    use objc2_core_foundation::CFMutableDictionary;
    use objc2_core_media::{CMSampleTimingInfo, CMVideoFormatDescriptionCreateForImageBuffer, kCMTimeInvalid};
    use objc2_core_video::{
        CVPixelBufferCreate, kCVPixelFormatType_32BGRA, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
    };
    use objc2_foundation::NSError;
    use objc2_screen_capture_kit::{
        SCStream, SCStreamDelegate, SCStreamErrorDomain, SCStreamOutput, SCStreamOutputType,
    };

    use super::super::Output;
    use super::super::start::start;
    use super::*;

    const SIZE: [usize; 2] = [6, 5];

    fn buffer(format: u32) -> CFRetained<CVPixelBuffer> {
        let mut made = ptr::null_mut();
        // SAFETY: `made` outlives the call, which gives away what it makes.
        unsafe {
            CVPixelBufferCreate(None, SIZE[0], SIZE[1], format, None, NonNull::from(&mut made));
            CFRetained::from_raw(NonNull::new(made).unwrap())
        }
    }

    /// Row y holds y * 10 + x, and y * 10 + 100 + x the bytes of its colours.
    fn painted() -> CFRetained<CVPixelBuffer> {
        let buffer = buffer(FORMAT);
        // SAFETY: it is locked for writing, and has that many rows.
        unsafe {
            CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
            for (plane, first) in [(0, 0), (1, 100)] {
                let start: *mut u8 = CVPixelBufferGetBaseAddressOfPlane(&buffer, plane).cast();
                let stride = CVPixelBufferGetBytesPerRowOfPlane(&buffer, plane);
                for y in 0..CVPixelBufferGetHeightOfPlane(&buffer, plane) {
                    for x in 0..SIZE[0] {
                        start.add(y * stride + x).write((first + y * 10 + x) as u8);
                    }
                }
            }
            CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
        }
        buffer
    }

    /// As the stream hands them out.
    fn sample(buffer: &CVPixelBuffer, notes: &[(&NSString, i64)]) -> CFRetained<CMSampleBuffer> {
        let (mut format, mut made) = (ptr::null(), ptr::null_mut());
        // SAFETY: both outlive the calls, which give away what they make; the
        // notes on a sample are dictionaries that can be written to.
        unsafe {
            CMVideoFormatDescriptionCreateForImageBuffer(None, buffer, NonNull::from(&mut format));
            let format = CFRetained::from_raw(NonNull::new(format.cast_mut()).unwrap());
            let mut never = CMSampleTimingInfo {
                duration: kCMTimeInvalid,
                presentationTimeStamp: kCMTimeInvalid,
                decodeTimeStamp: kCMTimeInvalid,
            };
            let (when, out) = (NonNull::from(&mut never), NonNull::from(&mut made));
            CMSampleBuffer::create_ready_with_image_buffer(None, buffer, &format, when, out);
            let sample = CFRetained::from_raw(NonNull::new(made).unwrap());
            let written = sample.sample_attachments_array(true).unwrap();
            let written = written.cast_unchecked::<CFMutableDictionary<CFString, CFType>>();
            for (name, value) in notes {
                let name: &CFString = name.as_ref();
                written.get(0).unwrap().set(name, &CFNumber::new_i64(*value));
            }
            sample
        }
    }

    fn call(status: SCFrameStatus, seconds_ago: f64) -> CFRetained<CMSampleBuffer> {
        let ticks = (seconds_ago * CVGetHostClockFrequency()) as u64;
        // SAFETY: names of the system.
        let (kind, shown) = unsafe { (SCStreamFrameInfoStatus, SCStreamFrameInfoDisplayTime) };
        let shown = (shown, (CVGetCurrentHostTime() - ticks) as i64);
        sample(&painted(), &[(kind, status.0 as i64), shown])
    }

    fn said(status: SCFrameStatus, seconds_ago: f64) -> Option<Event<Buffer>> {
        event(&call(status, seconds_ago))
    }

    #[test]
    fn the_pixels_are_read_where_they_are() {
        let rows = |plane: &Plane, length: usize| -> Vec<Vec<u8>> {
            let rows = plane.bytes.chunks(plane.stride);
            rows.map(|row| row[..length].to_vec()).collect()
        };
        let read = |planes: Planes| {
            assert_eq!([planes.width, planes.height], SIZE);
            (rows(&planes.light, 6), rows(&planes.colours, 6))
        };
        let (light, colours) = Buffer(painted()).read(read).unwrap();
        assert_eq!((light.len(), &light[4][..]), (5, &[40, 41, 42, 43, 44, 45][..]));
        assert_eq!(
            (colours.len(), &colours[2][..]),
            (3, &[120, 121, 122, 123, 124, 125][..])
        );
        for other in [
            kCVPixelFormatType_32BGRA,
            kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
        ] {
            let other = Buffer(buffer(other));
            assert_eq!(other.read(|_| ()), None, "nothing is taken for what it is not");
        }
    }

    #[test]
    fn a_picture_says_when_it_was_on_the_screen_and_whether_it_is_new() {
        for (status, expected) in [
            (SCFrameStatus::Started, true),
            (SCFrameStatus::Complete, true),
            (SCFrameStatus::Idle, false),
        ] {
            let Some(Event::Picture { pixels, at, is_new }) = said(status, 60.0) else {
                panic!("a picture")
            };
            assert_eq!(is_new, expected);
            let ago = at.elapsed().as_secs_f64();
            assert!((60.0..65.0).contains(&ago), "{ago}");
            assert!(pixels.read(|_| ()).is_some());
        }
        for status in [SCFrameStatus::Blank, SCFrameStatus::Suspended, SCFrameStatus::Stopped] {
            assert!(matches!(said(status, 0.0), Some(Event::Blank)));
        }
    }

    #[test]
    fn nothing_is_read_from_a_sample_that_was_taken_back() {
        let sample = call(SCFrameStatus::Complete, 0.0);
        // SAFETY: nobody waits for it to be taken back.
        unsafe { sample.invalidate() };
        assert!(event(&sample).is_none());
    }

    #[test]
    fn what_the_stream_says_is_passed_on() {
        let (told, heard) = channel();
        let (starts, wanted) = start();
        let output = Output::new(told, starts);
        // SAFETY: a stream that never starts, and calls as it makes them.
        unsafe {
            let stream = SCStream::new();
            let sample = call(SCFrameStatus::Complete, 0.0);
            output.stream_didOutputSampleBuffer_ofType(&stream, &sample, SCStreamOutputType::Screen);
            output.stream_didStopWithError(&stream, &NSError::new(-3821, SCStreamErrorDomain));
        }
        assert!(matches!(heard.try_recv(), Ok(Event::Picture { is_new: true, .. })));
        assert!(matches!(heard.try_recv(), Ok(Event::Ended(_))));
        assert_eq!(wanted.wait(Duration::ZERO), Ok(()), "so it runs");
    }

    #[test]
    fn a_picture_of_an_unknown_time_is_not_used() {
        assert!(event(&sample(&painted(), &[])).is_none());
    }
}
