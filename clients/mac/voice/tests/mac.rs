//! What only a real Mac shows. The microphone is open for a few seconds: what
//! it hears is counted, and nothing of it is kept. The keychain gets a made-up
//! secret in a service of its own, and loses it again. Apple recognizes a
//! sentence that a voice of the Mac says into a file.
//!
//! `cargo test --release -p freefall-voice --test mac -- --ignored --nocapture --test-threads 1`
//!
//! The terminal that runs it needs the permissions for the microphone and for
//! speech recognition: they are never asked for here.
#![cfg(target_os = "macos")]

use std::hash::{BuildHasher, RandomState};
use std::ptr::{self, NonNull};
use std::time::{Duration, Instant};

use freefall_voice::{Access, Heard, Keychain, Microphone, Permission, RATE, inputs, transcribe};
use objc2_core_audio::{
    AudioHardwareCreateAggregateDevice, AudioHardwareDestroyAggregateDevice, AudioObjectGetPropertyData, AudioObjectID,
    AudioObjectPropertyAddress, kAudioAggregateDeviceIsPrivateKey, kAudioAggregateDeviceNameKey,
    kAudioAggregateDeviceSubDeviceListKey, kAudioAggregateDeviceUIDKey, kAudioDevicePropertyDeviceUID,
    kAudioHardwarePropertyDefaultInputDevice, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    kAudioSubDeviceUIDKey,
};
use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use tokio::sync::mpsc::UnboundedReceiver;

#[test]
#[ignore = "opens the microphone of this Mac for a few seconds"]
fn the_microphone_hears_also_after_it_was_unplugged() {
    let access = Permission::Microphone.access();
    assert_eq!(access, Access::Allowed, "this terminal may not use the microphone");
    let id = format!("ai.freefall.test.{}", std::process::id());
    let own = OwnInput::new(&id);
    assert!(inputs().iter().any(|input| input.id == id));

    let opened = Instant::now();
    let (microphone, mut heard) = Microphone::open(Some(&id));
    println!("open: {:?}", opened.elapsed());
    listen(&mut heard, 1);
    println!("the first 40 ms: after {:?}", opened.elapsed());

    let (since, cpu) = (Instant::now(), cpu_time());
    let count = listen(&mut heard, 3 * RATE as usize);
    let (lasted, busy) = (since.elapsed(), cpu_time() - cpu);
    println!("{:.0} samples in a second", count as f64 / lasted.as_secs_f64());
    println!("CPU: {:.2} %", 100.0 * busy.as_secs_f64() / lasted.as_secs_f64());

    drop(own);
    while inputs().iter().any(|input| input.id == id) {
        std::thread::sleep(Duration::from_millis(1));
    }
    let gone = Instant::now();
    listen(&mut heard, 2 * RATE as usize);
    println!("two seconds of the next one: after {:?}", gone.elapsed());

    let closed = Instant::now();
    drop(microphone);
    while let Some(more) = heard.blocking_recv() {
        assert!(matches!(more, Heard::Sound { .. }), "{more:?}");
    }
    println!("closed: {:?}", closed.elapsed());
}

/// Until so many samples came: how many it were.
fn listen(heard: &mut UnboundedReceiver<Heard>, least: usize) -> usize {
    let mut count = 0;
    while count < least {
        match heard.blocking_recv() {
            Some(Heard::Sound { samples, .. }) => count += samples.len(),
            end => panic!("{end:?} after {count} samples"),
        }
    }
    count
}

/// The microphone that the Mac uses, once more, for this program only.
struct OwnInput(AudioObjectID);

impl OwnInput {
    fn new(id: &str) -> OwnInput {
        let key = |key: &std::ffi::CStr| CFString::from_str(key.to_str().unwrap());
        let real = CFDictionary::from_slices(&[&*key(kAudioSubDeviceUIDKey)], &[&*default_input()]);
        let parts = CFArray::from_objects(&[&*real]);
        let (id, yes) = (CFString::from_str(id), CFNumber::new_i32(1));
        let keys = [
            key(kAudioAggregateDeviceUIDKey),
            key(kAudioAggregateDeviceNameKey),
            key(kAudioAggregateDeviceIsPrivateKey),
            key(kAudioAggregateDeviceSubDeviceListKey),
        ];
        let values: [&CFType; 4] = [&id, &id, &yes, &parts];
        let description = CFDictionary::from_slices(&keys.each_ref().map(|key| &**key), &values);
        let mut device = 0;
        // SAFETY: these are the keys that Apple documents, with their types.
        let status = unsafe { AudioHardwareCreateAggregateDevice(description.as_opaque(), NonNull::from(&mut device)) };
        assert_eq!(status, 0);
        OwnInput(device)
    }
}

impl Drop for OwnInput {
    fn drop(&mut self) {
        // SAFETY: it was made here.
        unsafe { AudioHardwareDestroyAggregateDevice(self.0) };
    }
}

fn default_input() -> CFRetained<CFString> {
    let device: AudioObjectID = read(
        kAudioObjectSystemObject as u32,
        kAudioHardwarePropertyDefaultInputDevice,
        0,
    );
    let id: *mut CFString = read(device, kAudioDevicePropertyDeviceUID, ptr::null_mut());
    // SAFETY: the caller releases it.
    unsafe { CFRetained::from_raw(NonNull::new(id).unwrap()) }
}

/// `value`: of the type that Apple documents for the property.
fn read<T>(object: AudioObjectID, selector: u32, mut value: T) -> T {
    let address = AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: 0,
    };
    let mut size = size_of::<T>() as u32;
    // SAFETY: there is room for the value.
    let status = unsafe {
        let into = NonNull::from(&mut value).cast();
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            into,
        )
    };
    assert_eq!(status, 0);
    value
}

fn cpu_time() -> Duration {
    // SAFETY: nothing but numbers, and it is written over.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: there is room for it.
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &raw mut usage) };
    let time = |time: libc::timeval| Duration::new(time.tv_sec as u64, time.tv_usec as u32 * 1_000);
    time(usage.ru_utime) + time(usage.ru_stime)
}

#[test]
#[ignore = "writes a made-up secret to the login keychain, and removes it"]
fn a_secret_is_in_the_keychain_until_it_is_removed() {
    let own = OwnKeychain::new();
    let (keychain, account) = (&own.0, "OPENROUTER_API_KEY");
    assert!(!keychain.has(account) && keychain.accounts().is_empty());
    assert_eq!(keychain.get(account), Ok(None));
    for secret in ["made-up", "another one, just as made-up"] {
        assert_eq!(keychain.set(account, secret), Ok(()));
        assert!(keychain.has(account));
        assert!(keychain.get(account) == Ok(Some(secret.into())));
        assert_eq!(keychain.accounts(), [account]);
    }
    assert_eq!(keychain.set("OPENAI_API_KEY", ""), Ok(()));
    assert_eq!(keychain.accounts(), ["OPENAI_API_KEY", account]);
    assert_eq!(keychain.get("OPENAI_API_KEY"), Ok(None), "nothing is no secret");
    assert_eq!((keychain.remove(account), keychain.remove(account)), (Ok(()), Ok(())));
    assert!(!keychain.has(account));
    let same = keychain.clone();
    drop(own);
    assert!(same.accounts().is_empty(), "nothing is left");
}

/// A service of this test. Nothing of it is left, also when the test fails.
struct OwnKeychain(Keychain);

impl OwnKeychain {
    fn new() -> OwnKeychain {
        let random = RandomState::new().hash_one(std::process::id());
        OwnKeychain(Keychain::new(&format!("ai.freefall.test.{random:016x}")))
    }
}

impl Drop for OwnKeychain {
    fn drop(&mut self) {
        for account in self.0.accounts() {
            let _ = self.0.remove(&account);
        }
    }
}

#[tokio::test]
#[ignore = "takes some seconds, and the permission for speech recognition"]
async fn apple_understands_a_recording_on_this_mac() {
    let access = Permission::Speech.access();
    assert_eq!(access, Access::Allowed, "this terminal may not recognize speech");
    let (sentence, pause) = (
        said("Please open the window and close the door."),
        vec![0; 2 * RATE as usize],
    );
    // The second is about as long as a recording may be.
    for times in [1, 28] {
        let recording = [&*sentence, &pause].concat().repeat(times);
        let since = Instant::now();
        let words = transcribe(&recording, "en").await.unwrap();
        println!(
            "{} s of sound: after {:?}",
            recording.len() / RATE as usize,
            since.elapsed()
        );
        assert_eq!(words.matches("close the door").count(), times, "{words}");
    }
    assert!(transcribe(&sentence, "xx").await.is_err(), "nobody speaks it");
}

/// By a voice of the Mac into a file, and not aloud.
fn said(text: &str) -> Vec<i16> {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("said.wav");
    let format = format!("--data-format=LEI16@{RATE}");
    let status = std::process::Command::new("/usr/bin/say")
        .args(["-v", "Samantha", &format, "-o"])
        .arg(&file)
        .arg(text)
        .status();
    assert!(status.unwrap().success());
    let bytes = std::fs::read(file).unwrap();
    let data = bytes.windows(4).position(|name| name == b"data").unwrap() + 8;
    bytes[data..]
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}
