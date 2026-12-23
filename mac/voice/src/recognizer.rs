//! Apple's speech recognition, on this Mac and nowhere else: for a recording
//! that the brain could not understand.

use std::ptr::NonNull;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use block2::RcBlock;
use freefall_protocol::media::RATE;
use objc2::AnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2_avf_audio::{AVAudioCommonFormat, AVAudioFormat, AVAudioPCMBuffer};
use objc2_foundation::{NSError, NSLocale, NSOperationQueue, NSString};
use objc2_speech::{SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognizer};
use tokio::sync::oneshot;

use crate::permission::{Access, Permission, ask_for_speech};

/// For the next words. Apple takes a few seconds for the longest recording,
/// and may never answer.
const PATIENCE: Duration = Duration::from_secs(60);

/// The words of a recording of 24 kHz and one channel. `language`: such as
/// `en` or `pt-BR`; an empty one is the language of this Mac.
///
/// It never leaves the Mac: a language that is not recognized here is refused.
/// macOS asks the user the first time.
pub async fn transcribe(samples: &[i16], language: &str) -> Result<String, String> {
    let (samples, language) = (samples.to_vec(), language.to_string());
    let (told, words) = oneshot::channel();
    let recognize = move || {
        let _ = told.send(autoreleasepool(|_| recognize(&samples, &language)));
    };
    // Not one of tokio's threads: it waits for them when the app quits, and
    // here Apple or the user may take their time.
    let thread = thread::Builder::new().name("recognizer".into());
    thread.spawn(recognize).map_err(|why| why.to_string())?;
    words.await.unwrap_or_else(|why| Err(why.to_string()))
}

fn recognize(samples: &[i16], language: &str) -> Result<String, String> {
    let sound = sound(samples).ok_or("the recording is empty")?;
    let recognizer = recognizer(language).ok_or("macOS does not recognize this language without the network")?;
    if !is_allowed() {
        return Err("Speech Recognition is not allowed".into());
    }
    let request = request();
    let (told, parts) = channel();
    let heard = RcBlock::new(move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
        // SAFETY: Apple lends them for this call.
        let _ = match unsafe { (result.as_ref(), error.as_ref()) } {
            (_, Some(error)) => told.send(Err(error.localizedDescription().to_string())),
            (Some(result), None) => told.send(Ok(Part::new(result))),
            (None, None) => Ok(()),
        };
    });
    // SAFETY: these objects stay on this thread, and what the block holds may
    // go to another.
    let task = unsafe {
        request.appendAudioPCMBuffer(&sound);
        request.endAudio();
        recognizer.recognitionTaskWithRequest_resultHandler(&request, &heard)
    };
    let parts = all(&parts).inspect_err(|_| {
        // SAFETY: a task may be cancelled at any time.
        unsafe { task.cancel() }
    })?;
    match join(parts) {
        words if words.is_empty() => Err("nothing was heard".into()),
        words => Ok(words),
    }
}

/// What Apple understood of the recording until somebody paused.
struct Part {
    /// Seconds from the beginning of the recording.
    at: f64,
    words: String,
    is_last: bool,
}

impl Part {
    fn new(result: &SFSpeechRecognitionResult) -> Part {
        // SAFETY: a result never changes.
        unsafe {
            let said = result.bestTranscription();
            Part {
                at: said.segments().firstObject().map_or(f64::MAX, |word| word.timestamp()),
                words: said.formattedString().to_string(),
                is_last: result.isFinal(),
            }
        }
    }
}

fn all(told: &Receiver<Result<Part, String>>) -> Result<Vec<Part>, String> {
    let mut parts: Vec<Part> = Vec::new();
    while parts.last().is_none_or(|part| !part.is_last) {
        parts.push(told.recv_timeout(PATIENCE).map_err(|_| "macOS did not answer")??);
    }
    Ok(parts)
}

/// After a pause of a second or two Apple begins again, and its last result
/// has only what came after it, or the same words once more. So each part
/// replaces what begins where it does, or later.
fn join(parts: Vec<Part>) -> String {
    let mut said: Vec<Part> = Vec::new();
    for part in parts {
        said.retain(|earlier| earlier.at < part.at);
        said.push(part);
    }
    let words: Vec<_> = said
        .into_iter()
        .map(|part| part.words)
        .filter(|words| !words.is_empty())
        .collect();
    words.join(" ")
}

/// Only one that needs no server for it. Of a language without a region Apple
/// takes one, such as `es-US`, and this Mac may have another, such as `es-ES`.
fn recognizer(language: &str) -> Option<Retained<SFSpeechRecognizer>> {
    let language = or_own(language);
    on_this_mac(&language).or_else(|| {
        // SAFETY: it only reads.
        let known = unsafe { SFSpeechRecognizer::supportedLocales() };
        let known = known.iter().map(|locale| locale.localeIdentifier().to_string());
        elsewhere(&language, known)
            .iter()
            .find_map(|language| on_this_mac(language))
    })
}

fn on_this_mac(language: &str) -> Option<Retained<SFSpeechRecognizer>> {
    let locale = NSLocale::localeWithLocaleIdentifier(&NSString::from_str(language));
    // The main thread, which is Apple's own choice, has other things to do.
    let queue = NSOperationQueue::new();
    // The parts come one after the other.
    queue.setMaxConcurrentOperationCount(1);
    // SAFETY: it stays on this thread.
    unsafe {
        let recognizer = SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale)?;
        recognizer.setQueue(&queue);
        recognizer.supportsOnDeviceRecognition().then_some(recognizer)
    }
}

fn or_own(language: &str) -> String {
    match language {
        "" => NSLocale::currentLocale().localeIdentifier().to_string(),
        _ => language.into(),
    }
}

/// The same language as it is spoken in all regions, always in the same order.
fn elsewhere(language: &str, known: impl Iterator<Item = String>) -> Vec<String> {
    fn bare(language: &str) -> Option<&str> {
        language.split(['-', '_']).next()
    }
    let mut same: Vec<_> = known.filter(|other| bare(other) == bare(language)).collect();
    same.sort();
    same
}

fn is_allowed() -> bool {
    match Permission::Speech.access() {
        Access::Allowed => true,
        Access::NotAsked => {
            let (told, answer) = channel();
            ask_for_speech(move |allowed| {
                let _ = told.send(allowed);
            });
            answer.recv().unwrap_or(false)
        }
        Access::SomeApps | Access::Denied | Access::Restricted => false,
    }
}

fn request() -> Retained<SFSpeechAudioBufferRecognitionRequest> {
    // SAFETY: it was made here, and nobody else has it yet.
    unsafe {
        let request = SFSpeechAudioBufferRecognitionRequest::new();
        request.setRequiresOnDeviceRecognition(true);
        request.setShouldReportPartialResults(false);
        request
    }
}

/// `None`: there is nothing in it.
fn sound(samples: &[i16]) -> Option<Retained<AVAudioPCMBuffer>> {
    let count = u32::try_from(samples.len()).ok().filter(|count| *count > 0)?;
    // SAFETY: it was made here, and nobody else has it yet.
    unsafe {
        let format = AVAudioFormat::initWithCommonFormat_sampleRate_channels_interleaved(
            AVAudioFormat::alloc(),
            AVAudioCommonFormat::PCMFormatInt16,
            f64::from(RATE),
            1,
            true,
        )?;
        let sound = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(AVAudioPCMBuffer::alloc(), &format, count)?;
        let into: NonNull<i16> = *sound.int16ChannelData().as_ref()?;
        // SAFETY: there is room for as many samples as it was made for.
        into.copy_from_nonoverlapping(NonNull::from(samples).cast(), samples.len());
        sound.setFrameLength(count);
        Some(sound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_never_leaves_this_mac() {
        let request = request();
        // SAFETY: on the thread where it was made.
        let (only_here, in_parts) = unsafe {
            (
                request.requiresOnDeviceRecognition(),
                request.shouldReportPartialResults(),
            )
        };
        assert!(only_here && !in_parts);
    }

    #[test]
    fn apple_gets_what_was_recorded() {
        let sound = sound(&[1, -2, 300]).unwrap();
        // SAFETY: on the thread where it was made, and three samples are
        // there.
        unsafe {
            let (format, samples) = (sound.format(), (*sound.int16ChannelData()).as_ptr());
            assert_eq!(
                (format.sampleRate(), format.channelCount(), sound.frameLength()),
                (24_000.0, 1, 3)
            );
            assert_eq!(std::slice::from_raw_parts(samples, 3), [1, -2, 300]);
        }
    }

    #[tokio::test]
    async fn without_sound_there_are_no_words() {
        assert_eq!(transcribe(&[], "en").await, Err("the recording is empty".into()));
    }

    #[test]
    fn a_pause_loses_no_words() {
        let words = |parts: &[(f64, &str)]| {
            let part = |(at, words): &(f64, &str)| Part {
                at: *at,
                words: words.to_string(),
                is_last: false,
            };
            join(parts.iter().map(part).collect())
        };
        assert_eq!(words(&[(0.0, "open the window")]), "open the window");
        assert_eq!(
            words(&[(0.0, "open"), (2.9, "the"), (6.2, "window")]),
            "open the window"
        );
        assert_eq!(
            words(&[(0.0, "open"), (4.3, "the window"), (4.3, "the window")]),
            "open the window",
            "again"
        );
        assert_eq!(
            words(&[(0.0, "open"), (4.3, "a window"), (0.0, "open the window")]),
            "open the window",
            "whole"
        );
        assert_eq!(
            words(&[(0.0, "open the window"), (f64::MAX, "")]),
            "open the window",
            "nothing more"
        );
        assert_eq!(words(&[(f64::MAX, "")]), "");
    }

    #[test]
    fn apple_waits_for_the_last_part() {
        let (told, parts) = channel();
        for (at, is_last) in [(0.0, false), (3.0, true), (9.0, false)] {
            let words = "words".into();
            told.send(Ok(Part { at, words, is_last })).unwrap();
        }
        assert_eq!(all(&parts).unwrap().len(), 2);
        told.send(Err("No speech detected".into())).unwrap();
        assert_eq!(all(&parts).err(), Some("No speech detected".into()));
    }

    #[test]
    fn the_language_is_the_users_or_that_of_the_mac() {
        assert_eq!(or_own("fr"), "fr");
        assert_eq!(or_own(""), NSLocale::currentLocale().localeIdentifier().to_string());
    }

    #[test]
    fn the_language_of_another_region_will_do() {
        let known = ["es-US", "en-US", "est-EE", "es-ES", "fr-FR"].map(String::from);
        for language in ["es", "es_MX"] {
            assert_eq!(elsewhere(language, known.clone().into_iter()), ["es-ES", "es-US"]);
        }
        assert!(elsewhere("xx", known.into_iter()).is_empty());
    }
}
