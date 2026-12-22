//! The microphones of this Mac, through Core Audio.

use std::ptr::NonNull;
use std::sync::Arc;

use block2::RcBlock;
use objc2_core_audio::{
    AudioDeviceCreateIOProcIDWithBlock, AudioDeviceDestroyIOProcID, AudioDeviceIOProcID, AudioDeviceStart,
    AudioDeviceStop, kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBuiltIn,
};
use objc2_core_audio_types::{AudioBufferList, AudioTimeStamp, kAudioFormatFlagIsFloat, kAudioFormatLinearPCM};

use crate::core_audio::{
    DEFAULT_INPUT, DEVICES, FORMAT, ID, INPUT_STREAMS, Listener, NAME, Object, SYSTEM, TRANSPORT, check,
};
use crate::lid;
use crate::microphone::{Bell, Inputs, Line};
use crate::ring::Ring;

/// The brain gets so many pieces of sound in a second. Waking up more often
/// is of no use.
const PIECES: u32 = 25;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    /// Stays the same when it was unplugged, and after a restart.
    pub id: String,
    pub name: String,
}

/// The microphones that are there now. None is opened for it.
pub fn inputs() -> Vec<Input> {
    let describe = |device: Object| {
        Some(Input {
            id: device.text(&ID)?,
            name: device.text(&NAME)?,
        })
    };
    devices().filter_map(describe).collect()
}

fn devices() -> impl Iterator<Item = Object> {
    let all = SYSTEM.list(&DEVICES).into_iter();
    all.filter(|device| !device.list(&INPUT_STREAMS).is_empty())
}

fn find(input: Option<&str>) -> Option<Object> {
    let wanted = input.and_then(|id| devices().find(|device| device.text(&ID).as_deref() == Some(id)));
    // Without any, it is an object that does not exist.
    wanted.or_else(|| SYSTEM.get(&DEFAULT_INPUT).filter(|device| *device != Object(0)))
}

/// Samples in a second, where it gives sound that can be read.
fn rate(stream: Object) -> Option<u32> {
    let format = stream.get(&FORMAT)?;
    let is_float = format.mFormatID == kAudioFormatLinearPCM
        && format.mFormatFlags & kAudioFormatFlagIsFloat != 0
        && format.mBitsPerChannel == 32;
    (is_float && format.mSampleRate >= 1.0).then_some(format.mSampleRate.round() as u32)
}

pub struct CoreAudio;

pub struct Device {
    is: Object,
    stream: Object,
    rate: u32,
    _io: Io,
    _silence: Option<Io>,
    _listeners: [Listener; 3],
}

impl Inputs for CoreAudio {
    type Device = Device;

    fn open(&self, input: Option<&str>, bell: &Bell) -> Result<Line<Device>, String> {
        let device = find(input).ok_or("there is no microphone")?;
        let stream = device
            .list(&INPUT_STREAMS)
            .first()
            .copied()
            .ok_or("the microphone is gone")?;
        let changed = || {
            let bell = bell.clone();
            move || bell.changed()
        };
        let listeners = [
            Listener::new(SYSTEM, &DEFAULT_INPUT, changed()),
            Listener::new(SYSTEM, &DEVICES, changed()),
            Listener::new(stream, &FORMAT, changed()),
        ];
        let rate = rate(stream).ok_or("the microphone gives sound in a format of its own")?;
        // Room for a second: this thread is never that late.
        let ring = Arc::new(Ring::new(rate as usize));
        let io = Io::start(device, hear(ring.clone(), bell.clone(), (rate / PIECES) as usize))?;
        let name = device.text(&NAME).unwrap_or_default();
        let silence = own_speaker(device).and_then(|speaker| Io::start(speaker, silence()).ok());
        let device = Device {
            is: device,
            stream,
            rate,
            _io: io,
            _silence: silence,
            _listeners: listeners,
        };
        Ok(Line {
            device,
            name,
            ring,
            rate,
        })
    }

    fn is_current(&self, device: &Device, input: Option<&str>) -> bool {
        find(input) == Some(device.is) && rate(device.stream) == Some(device.rate)
    }

    fn is_shut(&self, device: &Device) -> bool {
        device.is.get(&TRANSPORT) == Some(kAudioDeviceTransportTypeBuiltIn) && lid::is_closed()
    }

    fn is_wireless(&self, device: &Device) -> bool {
        is_wireless(device.is)
    }
}

fn is_wireless(device: Object) -> bool {
    device.get(&TRANSPORT) == Some(kAudioDeviceTransportTypeBluetooth)
}

/// Of a wireless headset, to which silence is played for as long as its
/// microphone is open. AirPods hang up after three seconds without any. macOS
/// sends it by itself, but once a short sound was played meanwhile, such as
/// the one for a key that nobody takes, it forgets to (macOS 27.0).
fn own_speaker(microphone: Object) -> Option<Object> {
    let id = microphone.text(&ID).filter(|_| is_wireless(microphone))?;
    let speaker = speaker_of(&id)?;
    let all = SYSTEM.list(&DEVICES);
    all.into_iter()
        .find(|device| device.text(&ID).as_ref() == Some(&speaker))
}

/// macOS makes two devices of a headset, and names them after its address.
fn speaker_of(microphone: &str) -> Option<String> {
    Some(format!("{}:output", microphone.strip_suffix(":input")?))
}

/// The sound to be played comes as zeros, for whoever has something to add.
fn silence() -> Block {
    RcBlock::new(|_, _, _, _, _| ())
}

type Block = RcBlock<
    dyn Fn(
        NonNull<AudioTimeStamp>,
        NonNull<AudioBufferList>,
        NonNull<AudioTimeStamp>,
        NonNull<AudioBufferList>,
        NonNull<AudioTimeStamp>,
    ),
>;

/// On the thread of the sound: nothing here waits, or asks for memory.
fn hear(ring: Arc<Ring>, bell: Bell, piece: usize) -> Block {
    RcBlock::new(move |_, sound: NonNull<AudioBufferList>, _, _, _| {
        // SAFETY: Core Audio lends it for this call.
        let sound = unsafe { sound.as_ref() };
        let first = &sound.mBuffers[0];
        if sound.mNumberBuffers == 0 || first.mData.is_null() {
            return;
        }
        let count = first.mDataByteSize as usize / size_of::<f32>();
        // SAFETY: so much of it is there, and it is `f32`: the format says so.
        let samples = unsafe { std::slice::from_raw_parts(first.mData.cast::<f32>(), count) };
        ring.write(first_channel(samples, first.mNumberChannels as usize));
        if ring.waiting() >= piece {
            bell.ring();
        }
    })
}

/// Never a mix: a microphone may have channels that say nothing of where they
/// are, and Core Audio mixes those to silence.
fn first_channel(samples: &[f32], channels: usize) -> impl Iterator<Item = f32> {
    samples.iter().copied().step_by(channels.max(1))
}

/// Calls for as long as this lives.
struct Io {
    device: Object,
    id: AudioDeviceIOProcID,
}

impl Io {
    fn start(device: Object, hear: Block) -> Result<Io, String> {
        const REFUSED: &str = "the microphone does not open";
        let mut id = None;
        // SAFETY: the block may run on any thread, and Core Audio holds it
        // until its id is destroyed.
        let made = unsafe {
            AudioDeviceCreateIOProcIDWithBlock(NonNull::from(&mut id), device.0, None, RcBlock::as_ptr(&hear))
        };
        check(made, REFUSED)?;
        let io = Io { device, id };
        // SAFETY: the id is of this device.
        check(unsafe { AudioDeviceStart(device.0, id) }, REFUSED)?;
        Ok(io)
    }
}

impl Drop for Io {
    fn drop(&mut self) {
        // SAFETY: the id is of this device, and nothing uses it after this.
        unsafe {
            AudioDeviceStop(self.device.0, self.id);
            AudioDeviceDestroyIOProcID(self.device.0, self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use objc2_core_audio::{kAudioDevicePropertyDeviceIsRunning, kAudioObjectPropertyScopeGlobal};

    use super::*;
    use crate::chunks::{Chunks, level};
    use crate::core_audio::{Property, property};
    use crate::microphone::Microphone;

    /// Of many channels, as a device gives them: one sample of each in turn.
    fn sound(channels: usize, heard: usize) -> Vec<f32> {
        let sample = |at: usize| match at % channels == heard {
            true => 0.25 * (std::f32::consts::TAU * 440.0 / 48_000.0 * (at / channels) as f32).sin(),
            false => 0.0,
        };
        (0..4_800 * channels).map(sample).collect()
    }

    fn heard(channels: usize, heard: usize) -> Vec<f64> {
        let mut chunks = Chunks::default();
        let first: Vec<_> = first_channel(&sound(channels, heard), channels).collect();
        chunks.feed(&first, 48_000);
        chunks.finish().iter().map(|chunk| level(chunk)).collect()
    }

    #[test]
    fn the_first_channel_is_heard_whatever_the_others_are() {
        for channels in [1, 2, 3, 9] {
            let levels = heard(channels, 0);
            assert_eq!(levels.len(), 3);
            assert!(
                levels.iter().all(|level| *level > 0.6),
                "{channels} channels: {levels:?}"
            );
        }
        for channels in [2, 3, 9] {
            assert_eq!(heard(channels, 1), [0.0; 3], "{channels} channels");
        }
    }

    #[test]
    fn the_speaker_of_a_headset_is_told_by_its_address() {
        let speaker = speaker_of("00-11-22-33-44-55:input");
        assert_eq!(speaker.as_deref(), Some("00-11-22-33-44-55:output"));
        assert_eq!(speaker_of("BuiltInMicrophoneDevice"), None);
    }

    #[test]
    fn the_microphones_are_told_without_opening_one() {
        for input in inputs() {
            assert!(!input.id.is_empty() && !input.name.is_empty());
        }
    }

    #[test]
    #[ignore = "opens the microphone of this Mac for a moment"]
    fn a_headset_is_sent_silence_while_its_microphone_is_open() {
        /// In this process.
        const RUNS: Property<u32> = property(kAudioDevicePropertyDeviceIsRunning, kAudioObjectPropertyScopeGlobal);
        let Some(speaker) = find(None).and_then(own_speaker) else {
            return println!("the microphone of this Mac is no wireless headset");
        };
        let runs = || speaker.get(&RUNS);
        assert_eq!(runs(), Some(0));
        let (microphone, mut heard) = Microphone::open(None);
        println!("{:?}", heard.blocking_recv());
        assert_eq!(runs(), Some(1));
        drop(microphone);
        while heard.blocking_recv().is_some() {}
        assert_eq!(runs(), Some(0));
    }
}
