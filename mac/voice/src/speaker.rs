//! The speaker that the user picked for this Mac, also when they pick another
//! one in the middle of a word.

use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::Arc;

use freefall_protocol::media::RATE;
use objc2_audio_toolbox::{
    AURenderCallbackStruct, AudioComponentDescription, AudioComponentFindNext, AudioComponentInstanceDispose,
    AudioComponentInstanceNew, AudioOutputUnitStart, AudioOutputUnitStop, AudioUnit, AudioUnitInitialize,
    AudioUnitPropertyID, AudioUnitRenderActionFlags, AudioUnitSetProperty, AudioUnitUninitialize,
    kAudioUnitManufacturer_Apple, kAudioUnitProperty_SetRenderCallback, kAudioUnitProperty_StreamFormat,
    kAudioUnitScope_Input, kAudioUnitSubType_DefaultOutput, kAudioUnitType_Output,
};
use objc2_core_audio_types::{
    AudioBufferList, AudioStreamBasicDescription, AudioTimeStamp, kAudioFormatFlagIsFloat, kAudioFormatFlagIsPacked,
    kAudioFormatLinearPCM,
};

use crate::core_audio::check;
use crate::player::Output;
use crate::ring::Ring;

const REFUSED: &str = "the speaker does not start";

pub struct Speaker {
    ring: Arc<Ring>,
    /// `None`: it did not work, and the next start makes another one.
    unit: Option<Unit>,
}

impl Speaker {
    /// It is ready to start then: the first word does not wait for that.
    pub fn new(ring: Arc<Ring>) -> Speaker {
        let unit = Unit::new(ring.clone()).ok();
        Speaker { ring, unit }
    }
}

impl Output for Speaker {
    fn start(&mut self) -> Result<(), String> {
        let unit = match self.unit.take() {
            Some(unit) => unit,
            None => Unit::new(self.ring.clone())?,
        };
        // SAFETY: the unit is there until it is dropped.
        check(unsafe { AudioOutputUnitStart(unit.is) }, REFUSED)?;
        self.unit = Some(unit);
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(unit) = &self.unit {
            // SAFETY: the unit is there until it is dropped.
            unsafe { AudioOutputUnitStop(unit.is) };
        }
    }
}

/// Core Audio's own for the speaker in use: it follows the user to another
/// one, and gives it the sound at its rate and on its channels.
struct Unit {
    is: AudioUnit,
    /// Lent to `is`, which reads from it until it is gone.
    ring: Arc<Ring>,
}

impl Unit {
    fn new(ring: Arc<Ring>) -> Result<Unit, String> {
        let kind = AudioComponentDescription {
            componentType: kAudioUnitType_Output,
            componentSubType: kAudioUnitSubType_DefaultOutput,
            componentManufacturer: kAudioUnitManufacturer_Apple,
            componentFlags: 0,
            componentFlagsMask: 0,
        };
        let mut unit = ptr::null_mut();
        // SAFETY: a description, and room for the unit.
        let made = unsafe {
            let component = AudioComponentFindNext(ptr::null_mut(), NonNull::from(&kind));
            AudioComponentInstanceNew(component, NonNull::from(&mut unit))
        };
        check(made, REFUSED)?;
        let unit = Unit { is: unit, ring };
        let sample = size_of::<f32>() as u32;
        let format = AudioStreamBasicDescription {
            mSampleRate: f64::from(RATE),
            mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
            mBytesPerPacket: sample,
            mFramesPerPacket: 1,
            mBytesPerFrame: sample,
            mChannelsPerFrame: 1,
            mBitsPerChannel: 8 * sample,
            mReserved: 0,
        };
        let source = AURenderCallbackStruct {
            inputProc: Some(render),
            inputProcRefCon: Arc::as_ptr(&unit.ring).cast_mut().cast(),
        };
        // SAFETY: both have the type that Apple documents for the property,
        // and the ring is there for as long as the unit.
        unsafe {
            unit.set(kAudioUnitProperty_StreamFormat, &format)?;
            unit.set(kAudioUnitProperty_SetRenderCallback, &source)?;
            check(AudioUnitInitialize(unit.is), REFUSED)?;
        }
        Ok(unit)
    }

    /// # Safety
    /// `value` is of the type that the property has.
    unsafe fn set<T>(&self, property: AudioUnitPropertyID, value: &T) -> Result<(), String> {
        let (value, size) = (ptr::from_ref(value).cast(), size_of::<T>() as u32);
        // SAFETY: as promised by the caller. The unit copies it.
        check(
            unsafe { AudioUnitSetProperty(self.is, property, kAudioUnitScope_Input, 0, value, size) },
            REFUSED,
        )
    }
}

impl Drop for Unit {
    fn drop(&mut self) {
        // SAFETY: nothing uses the unit after this.
        unsafe {
            AudioUnitUninitialize(self.is);
            AudioComponentInstanceDispose(self.is);
        }
    }
}

/// On the thread of the sound: nothing here waits, or asks for memory.
unsafe extern "C-unwind" fn render(
    ring: NonNull<c_void>,
    _: NonNull<AudioUnitRenderActionFlags>,
    _: NonNull<AudioTimeStamp>,
    _: u32,
    _: u32,
    sound: *mut AudioBufferList,
) -> i32 {
    // SAFETY: the unit was made with it.
    let ring = unsafe { ring.cast::<Ring>().as_ref() };
    // SAFETY: Core Audio lends it for this call: one channel, so one buffer.
    let Some(buffer) = (unsafe { sound.as_mut() }).map(|sound| &mut sound.mBuffers[0]) else {
        return 0;
    };
    let count = buffer.mDataByteSize as usize / size_of::<f32>();
    if !buffer.mData.is_null() {
        // SAFETY: there is room for so much, of the format it was given.
        let samples = unsafe { std::slice::from_raw_parts_mut(buffer.mData.cast::<f32>(), count) };
        let there = ring.read(samples);
        samples[there..].fill(0.0);
    }
    0
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    #[ignore = "plays a second of silence on this Mac"]
    fn the_speaker_takes_what_is_in_the_ring() {
        let ring = Arc::new(Ring::new(RATE as usize));
        for name in ["the first", "a second"] {
            let since = Instant::now();
            let mut speaker = Speaker::new(ring.clone());
            println!("{name} speaker is ready after {:?}", since.elapsed());
            for _ in 0..3 {
                ring.write([0.0; RATE as usize / 4]);
                let since = Instant::now();
                speaker.start().unwrap();
                let started = since.elapsed();
                while ring.waiting() == RATE as usize / 4 {
                    std::hint::spin_loop();
                }
                println!("starting: {started:?}, the first slice: after {:?}", since.elapsed());
                while ring.waiting() > 0 {
                    std::thread::yield_now();
                }
                println!("250 ms were played after {:?}", since.elapsed());
                let since = Instant::now();
                speaker.stop();
                println!("stopping: {:?}", since.elapsed());
                ring.write([0.0; 10]);
                std::thread::sleep(std::time::Duration::from_millis(50));
                assert_eq!(ring.waiting(), 10, "it is off");
                ring.clear();
            }
        }
    }
}
