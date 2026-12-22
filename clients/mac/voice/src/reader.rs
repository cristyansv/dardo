//! Reads the replies aloud with a voice of the Mac. On a thread of its own,
//! where the voice stays: it takes its time to load.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2_avf_audio::{
    AVSpeechBoundary, AVSpeechSynthesisVoice, AVSpeechSynthesizer, AVSpeechUtterance,
    AVSpeechUtteranceMaximumSpeechRate, AVSpeechUtteranceMinimumSpeechRate,
};
use objc2_foundation::NSString;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    pub id: String,
    pub name: String,
    /// With its country, such as `en-US`.
    pub language: String,
}

/// The voices of this Mac, by language and name. It takes a moment: not for
/// the main thread.
pub fn voices() -> Vec<Voice> {
    // SAFETY: a voice never changes.
    let describe = |voice: Retained<AVSpeechSynthesisVoice>| unsafe {
        Voice {
            id: voice.identifier().to_string(),
            name: voice.name().to_string(),
            language: voice.language().to_string(),
        }
    };
    // SAFETY: it only reads.
    let mut voices: Vec<_> = unsafe { AVSpeechSynthesisVoice::speechVoices() }
        .into_iter()
        .map(describe)
        .collect();
    voices.sort_by(|a, b| (&a.language, &a.name).cmp(&(&b.language, &b.name)));
    voices
}

/// Dropped, it is silent at once.
pub struct Reader {
    orders: Sender<Order>,
}

enum Order {
    Say(String),
    Stop,
}

impl Reader {
    /// `voice`: the `id` of one of [`voices`]. Without one, or when it is not
    /// there any more, it is the Mac's own for the language of the user.
    /// `rate`: from 0 to 1, and 0.5 is how people speak.
    pub fn new(voice: Option<&str>, rate: f64) -> Reader {
        let (orders, todo) = channel();
        let voice = voice.map(String::from);
        let work = move || autoreleasepool(|_| Aloud::new(voice.as_deref(), rate)).work(todo);
        // Without a thread nothing is read aloud, and everything else works.
        let _ = thread::Builder::new().name("reader".into()).spawn(work);
        Reader { orders }
    }

    /// After what it is saying now.
    pub fn say(&self, text: &str) {
        if let Some(line) = line(text) {
            let _ = self.orders.send(Order::Say(line.into()));
        }
    }

    /// At once, and what waited is not said either.
    pub fn stop(&self) {
        let _ = self.orders.send(Order::Stop);
    }
}

/// What there is to say of a text.
fn line(text: &str) -> Option<&str> {
    Some(text.trim()).filter(|line| !line.is_empty())
}

struct Aloud {
    synthesizer: Retained<AVSpeechSynthesizer>,
    voice: Option<Retained<AVSpeechSynthesisVoice>>,
    rate: f32,
}

impl Aloud {
    fn new(voice: Option<&str>, rate: f64) -> Aloud {
        // SAFETY: a number of the system, there for as long as the program
        // runs.
        let (slowest, fastest) = unsafe { (AVSpeechUtteranceMinimumSpeechRate, AVSpeechUtteranceMaximumSpeechRate) };
        // SAFETY: the synthesizer stays on this thread.
        unsafe {
            Aloud {
                synthesizer: AVSpeechSynthesizer::new(),
                voice: voice.and_then(|id| AVSpeechSynthesisVoice::voiceWithIdentifier(&NSString::from_str(id))),
                rate: slowest + (fastest - slowest) * rate.clamp(0.0, 1.0) as f32,
            }
        }
    }

    fn work(self, orders: Receiver<Order>) {
        self.warm();
        for order in orders {
            autoreleasepool(|_| match order {
                // SAFETY: each line is said once.
                Order::Say(line) => unsafe { self.synthesizer.speakUtterance(&self.utterance(&line)) },
                Order::Stop => self.stop(),
            });
        }
        self.stop();
    }

    /// Says something to nobody. The first line would wait half a second for
    /// the voice to load.
    fn warm(&self) {
        let nobody = RcBlock::new(|_| {});
        // SAFETY: the block is copied, and may run anywhere.
        autoreleasepool(|_| unsafe {
            let something = self.utterance(".");
            self.synthesizer
                .writeUtterance_toBufferCallback(&something, RcBlock::as_ptr(&nobody));
        });
    }

    fn utterance(&self, line: &str) -> Retained<AVSpeechUtterance> {
        // SAFETY: it was made here, and nobody else has it yet.
        unsafe {
            let utterance = AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str(line));
            utterance.setVoice(self.voice.as_deref());
            utterance.setRate(self.rate);
            utterance
        }
    }

    fn stop(&self) {
        // SAFETY: on the thread where the synthesizer was made.
        unsafe { self.synthesizer.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate) };
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn a_line_is_what_there_is_to_say() {
        assert_eq!(line("  I typed hello\n"), Some("I typed hello"));
        assert_eq!((line(""), line(" \n\t ")), (None, None));
    }

    #[test]
    fn it_is_said_in_the_voice_and_as_fast_as_the_user_wants() {
        let voice = voices().into_iter().next();
        let id = voice.as_ref().map(|voice| voice.id.as_str());
        for (rate, as_apple_counts) in [(-1.0, 0.0), (0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (7.0, 1.0)] {
            let said = Aloud::new(id, rate).utterance("I typed hello");
            // SAFETY: it stays on this thread, and a voice never changes.
            let (text, rate, voice) = unsafe {
                (
                    said.speechString(),
                    said.rate(),
                    said.voice().map(|voice| voice.identifier()),
                )
            };
            assert_eq!((text.to_string().as_str(), rate), ("I typed hello", as_apple_counts));
            assert_eq!(voice.map(|voice| voice.to_string()).as_deref(), id);
        }
    }

    #[test]
    fn a_voice_that_is_gone_is_the_macs_own() {
        assert!(Aloud::new(Some("ai.freefall.test.nobody"), 0.5).voice.is_none());
    }

    #[test]
    fn voices_are_listed_by_language_and_name() {
        let voices = voices();
        assert!(
            voices
                .iter()
                .all(|voice| !voice.id.is_empty() && !voice.name.is_empty())
        );
        assert!(voices.is_sorted_by_key(|voice| (voice.language.clone(), voice.name.clone())));
    }

    #[test]
    #[ignore = "speaks for some seconds, with the volume at zero"]
    fn it_speaks_and_stops() {
        let reader = Aloud::new(None, 0.5);
        let say = |line: &str| {
            let said = reader.utterance(line);
            // SAFETY: as in `Aloud`, on this thread.
            unsafe {
                said.setVolume(0.0);
                reader.synthesizer.speakUtterance(&said);
            }
            Instant::now()
        };
        // SAFETY: on the thread where it was made.
        let is_speaking = || unsafe { reader.synthesizer.isSpeaking() };
        let until = |speaking: bool, since: Instant| {
            while is_speaking() != speaking {
                assert!(since.elapsed() < Duration::from_secs(9), "speaking: {}", !speaking);
                thread::sleep(Duration::from_millis(1));
            }
            since.elapsed()
        };
        reader.warm();
        let since = say("I typed hello.");
        until(true, since);
        let spoken = until(false, since);
        println!("said after {spoken:?}");
        assert!(spoken > Duration::from_millis(400));
        say("I typed hello.");
        until(true, say("And then I typed it a second time."));
        let since = Instant::now();
        reader.stop();
        println!("silent after {:?}", until(false, since));
        assert!(
            since.elapsed() < Duration::from_millis(400),
            "none of the two is said to its end"
        );
    }
}
