//! What Core Audio says of the sound devices of this Mac and of the programs
//! that use them, and when that changes.

use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::ptr::{self, NonNull};

use block2::RcBlock;
use dispatch2::{DispatchQoS, DispatchQueue, DispatchRetained, GlobalQueueIdentifier};
use objc2_core_audio::{
    AudioObjectAddPropertyListenerBlock, AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
    AudioObjectPropertyAddress, AudioObjectPropertyScope, AudioObjectPropertySelector,
    AudioObjectRemovePropertyListenerBlock, kAudioDevicePropertyDeviceUID, kAudioDevicePropertyStreams,
    kAudioDevicePropertyTransportType, kAudioHardwarePropertyDefaultInputDevice, kAudioHardwarePropertyDevices,
    kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyElementMain, kAudioObjectPropertyElementWildcard,
    kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeInput,
    kAudioObjectPropertyScopeWildcard, kAudioObjectPropertySelectorWildcard, kAudioObjectSystemObject,
    kAudioProcessPropertyDevices, kAudioProcessPropertyIsRunningInput, kAudioProcessPropertyPID,
    kAudioStreamPropertyVirtualFormat,
};
use objc2_core_audio_types::AudioStreamBasicDescription;
use objc2_core_foundation::{CFRetained, CFString};

/// The system itself, a device, a stream of one, or a program.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Object(pub AudioObjectID);

pub const SYSTEM: Object = Object(kAudioObjectSystemObject as AudioObjectID);

/// Something that an object has, and the type of it.
pub struct Property<T: ?Sized> {
    address: AudioObjectPropertyAddress,
    value: PhantomData<T>,
}

/// What each of these is follows Apple's `AudioHardware.h`. [`Object::get`]
/// relies on it.
pub const DEVICES: Property<[Object]> = property(kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal);
pub const DEFAULT_INPUT: Property<Object> = property(
    kAudioHardwarePropertyDefaultInputDevice,
    kAudioObjectPropertyScopeGlobal,
);
pub const INPUT_STREAMS: Property<[Object]> = property(kAudioDevicePropertyStreams, kAudioObjectPropertyScopeInput);
pub const FORMAT: Property<AudioStreamBasicDescription> =
    property(kAudioStreamPropertyVirtualFormat, kAudioObjectPropertyScopeGlobal);
/// How it is connected.
pub const TRANSPORT: Property<u32> = property(kAudioDevicePropertyTransportType, kAudioObjectPropertyScopeGlobal);
pub const ID: Property<Text> = property(kAudioDevicePropertyDeviceUID, kAudioObjectPropertyScopeGlobal);
pub const NAME: Property<Text> = property(kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal);
/// Every program that has to do with sound. An older macOS tells of none.
pub const PROGRAMS: Property<[Object]> =
    property(kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyScopeGlobal);
pub const PID: Property<i32> = property(kAudioProcessPropertyPID, kAudioObjectPropertyScopeGlobal);
/// 1 while it does.
pub const USES_INPUT: Property<u32> = property(kAudioProcessPropertyIsRunningInput, kAudioObjectPropertyScopeGlobal);
/// The devices with an input that it has to do with, if only for its sound.
pub const INPUTS: Property<[Object]> = property(kAudioProcessPropertyDevices, kAudioObjectPropertyScopeInput);
/// Whatever changes of an object. It has no value, and can be listened to.
pub const ANYTHING: Property<()> = Property {
    address: AudioObjectPropertyAddress {
        mSelector: kAudioObjectPropertySelectorWildcard,
        mScope: kAudioObjectPropertyScopeWildcard,
        mElement: kAudioObjectPropertyElementWildcard,
    },
    value: PhantomData,
};

/// Whoever gets it releases it.
type Text = *mut CFString;

pub const fn property<T: ?Sized>(
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> Property<T> {
    Property {
        address: AudioObjectPropertyAddress {
            mSelector: selector,
            mScope: scope,
            mElement: kAudioObjectPropertyElementMain,
        },
        value: PhantomData,
    }
}

impl Object {
    pub fn get<T: Copy>(self, property: &Property<T>) -> Option<T> {
        let mut value = MaybeUninit::<T>::uninit();
        // SAFETY: the property has the type of the value.
        let size = unsafe { self.read(&property.address, NonNull::from(&mut value).cast(), size_of::<T>()) };
        // SAFETY: Core Audio wrote all of it.
        (size == size_of::<T>()).then(|| unsafe { value.assume_init() })
    }

    pub fn list(self, property: &Property<[Object]>) -> Vec<Object> {
        let mut size = 0;
        let address = NonNull::from(&property.address);
        // SAFETY: it only writes the size.
        unsafe { AudioObjectGetPropertyDataSize(self.0, address, 0, ptr::null(), NonNull::from(&mut size)) };
        let mut objects = vec![Object(0); size as usize / size_of::<Object>()];
        // SAFETY: there is room for so many objects, and they are only
        // numbers.
        let size = unsafe {
            let into = NonNull::from(objects.as_mut_slice()).cast();
            self.read(&property.address, into, size as usize)
        };
        // One may have gone since it was asked how many there are.
        objects.truncate(size / size_of::<Object>());
        objects
    }

    pub fn text(self, property: &Property<Text>) -> Option<String> {
        let text = NonNull::new(self.get(property)?)?;
        // SAFETY: it is documented that the caller releases it.
        Some(unsafe { CFRetained::from_raw(text) }.to_string())
    }

    /// How many bytes were written: 0 when it does not say.
    ///
    /// # Safety
    /// `into` has room for `size` bytes.
    unsafe fn read(self, address: &AudioObjectPropertyAddress, into: NonNull<u8>, size: usize) -> usize {
        let mut size = size as u32;
        let address = NonNull::from(address);
        // SAFETY: as promised by the caller; the rest is on the stack.
        let status = unsafe {
            AudioObjectGetPropertyData(self.0, address, 0, ptr::null(), NonNull::from(&mut size), into.cast())
        };
        if status == 0 { size as usize } else { 0 }
    }
}

/// Calls when something changes, until this is dropped.
pub struct Listener {
    object: Object,
    address: AudioObjectPropertyAddress,
    queue: DispatchRetained<DispatchQueue>,
    changed: RcBlock<dyn Fn(u32, NonNull<AudioObjectPropertyAddress>)>,
}

impl Listener {
    pub fn new<T: ?Sized>(object: Object, property: &Property<T>, changed: impl Fn() + Send + Sync + 'static) -> Self {
        let listener = Listener {
            object,
            address: property.address,
            queue: DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(DispatchQoS::UserInitiated)),
            changed: RcBlock::new(move |_, _| changed()),
        };
        let (address, changed) = (NonNull::from(&listener.address), RcBlock::as_ptr(&listener.changed));
        // SAFETY: Core Audio copies the address, and holds the block and the
        // queue until the listener is removed. The block may run anywhere.
        unsafe { AudioObjectAddPropertyListenerBlock(object.0, address, Some(&listener.queue), changed) };
        listener
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let (address, changed) = (NonNull::from(&self.address), RcBlock::as_ptr(&self.changed));
        // SAFETY: what it was added with.
        unsafe { AudioObjectRemovePropertyListenerBlock(self.object.0, address, Some(&self.queue), changed) };
    }
}

/// What went wrong, with Core Audio's code for it.
pub fn check(status: i32, what: &str) -> Result<(), String> {
    match status {
        0 => Ok(()),
        _ => Err(format!("{what} (Core Audio: {})", code(status))),
    }
}

/// Most codes are four letters.
fn code(status: i32) -> String {
    let letters = status.to_be_bytes();
    match letters.iter().all(|letter| (b' '..=b'~').contains(letter)) {
        true => letters.map(char::from).iter().collect(),
        false => status.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_has_the_code_apple_documents() {
        assert_eq!(check(0, "it does not open"), Ok(()));
        let nope = check(i32::from_be_bytes(*b"nope"), "it does not open");
        assert_eq!(nope, Err("it does not open (Core Audio: nope)".into()));
        let number = check(-50, "it does not open");
        assert_eq!(number, Err("it does not open (Core Audio: -50)".into()));
    }

    #[test]
    fn what_an_object_does_not_have_is_nothing() {
        let nobody = Object(0);
        assert!(nobody.get(&FORMAT).is_none());
        assert!(nobody.text(&NAME).is_none());
        assert!(nobody.list(&DEVICES).is_empty());
    }
}
