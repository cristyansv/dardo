//! Push to talk: the user holds the keys, speaks and lets go.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use freefall_gate::Question;
use freefall_kernel::phrases::Phrases;
use freefall_kernel::redact::redact;
use freefall_kernel::{Job, Recognizer, SpeechError};
use freefall_protocol::brain::{Point, Speaker};
use freefall_protocol::media::RATE;
use freefall_protocol::{ErrorEvent, ev};
use freefall_speech::{EarlyTranscriber, OnePhrase};
use freefall_text::text::{len, prefix};
use tokio::time::Instant;

use super::client::Client;
use super::wire::Wire;

const LONGEST: Duration = Duration::from_secs(120);
const MAX_SAMPLES: usize = RATE as usize * LONGEST.as_secs() as usize;
/// The app shows one short line over the screen.
const OVERLAY: usize = 40;
/// Of an error the app shows as one about speech.
pub const CODE: &str = "audio";

pub struct Talk {
    speech: Rc<dyn Recognizer>,
    /// Where all that they say goes.
    phrases: Phrases,
    /// Transcribe in the pause before the keys are let go.
    early: bool,
    client: Rc<Client>,
    /// Gets the words, which are none when nobody spoke.
    said: Rc<dyn Fn(String)>,
    unread: Unread,
    recording: RefCell<Recording>,
    transcribing: RefCell<Option<Job<()>>>,
    about: RefCell<Option<About>>,
}

/// Hears when the user was through, and why nobody could read what they said.
pub type Unread = Rc<dyn Fn(Instant, &str)>;

/// What the user can mean by what they said.
#[derive(Debug, Default)]
pub struct About {
    /// The line that waited for them when they began.
    pub question: Option<Question>,
    /// Whether something was at work then.
    pub was_busy: bool,
    /// Where they pointed at the end.
    pub pointer: Option<Point>,
    /// When that was.
    pub ended: Option<Instant>,
}

#[derive(Default)]
struct Recording {
    samples: Vec<i16>,
    /// Who hears it, from the first sound.
    speech: Option<Rc<dyn Recognizer>>,
    early: Option<EarlyTranscriber>,
    /// The user went on for too long, so nothing of it is kept.
    too_long: bool,
    asked: Option<Question>,
    was_busy: bool,
}

impl Talk {
    pub fn new(
        speech: Rc<dyn Recognizer>,
        phrases: Phrases,
        early: bool,
        client: Rc<Client>,
        said: Rc<dyn Fn(String)>,
        unread: Unread,
    ) -> Talk {
        Talk {
            speech,
            phrases,
            early,
            client,
            said,
            unread,
            recording: RefCell::default(),
            transcribing: RefCell::default(),
            about: RefCell::default(),
        }
    }

    /// What the microphone hears while the keys are down.
    pub fn hear(&self, samples: &[i16]) {
        let recording = &mut *self.recording.borrow_mut();
        if recording.too_long {
            return;
        }
        if recording.samples.len() + samples.len() > MAX_SAMPLES {
            *recording = Recording {
                too_long: true,
                ..Recording::default()
            };
            return;
        }
        if recording.samples.is_empty() {
            recording.asked = self.client.question();
            recording.was_busy = !self.client.wire.label().is_rest();
        }
        recording.samples.extend_from_slice(samples);
        let one_phrase = || OnePhrase::new(self.speech.clone(), self.phrases.clone(), [].into());
        let speech = recording.speech.get_or_insert_with(|| Rc::new(one_phrase()));
        if self.early {
            let start = || EarlyTranscriber::new(speech.clone(), RATE);
            recording.early.get_or_insert_with(start).feed(samples);
        }
    }

    /// The user let the keys go. `pointer`: where they pointed then.
    pub fn end(&self, pointer: Option<Point>) {
        let mut recording = self.recording.take();
        let (wire, ended) = (&self.client.wire, Instant::now());
        if recording.too_long {
            self.client.misheard();
            let why = format!("Over {} s. Say it in parts.", LONGEST.as_secs());
            (self.unread)(ended, &why);
            return tell(wire, &why, "Nothing was sent.", false);
        }
        // A second request can end while the first is still transcribed, and a
        // short press ends before the microphone has started.
        let mut transcribing = self.transcribing.borrow_mut();
        if transcribing.as_ref().is_some_and(|job| !job.is_finished()) {
            const WHY: &str = "Still transcribing, try again";
            self.client.misheard();
            (self.unread)(ended, WHY);
            return wire.error("audio_busy", WHY);
        }
        if recording.samples.is_empty() {
            self.client.misheard();
            return wire.error("audio_empty", "No audio: hold the talk keys");
        }
        let question = recording.asked.take();
        self.about.replace(Some(About {
            question,
            was_busy: recording.was_busy,
            pointer,
            ended: Some(ended),
        }));
        let client = self.client.clone();
        let (said, unread) = (self.said.clone(), self.unread.clone());
        *transcribing = Some(Job::spawn(async move {
            match words(recording).await {
                Ok(words) => said(words),
                Err(error) => {
                    // The app may try again with the speech model of the system.
                    let again = !matches!(error, SpeechError::TooLong { .. });
                    if !again {
                        client.misheard();
                    }
                    let why = short(&error);
                    unread(ended, &why);
                    tell(&client.wire, &why, &error.to_string(), again);
                }
            }
        }));
    }

    /// For whoever gets what the user said last. `None`: nobody here heard it.
    pub fn about(&self) -> Option<About> {
        self.about.take()
    }

    /// The microphone is for somebody else now.
    pub fn forget(&self) {
        self.recording.take();
    }

    /// The user stopped everything: also what they said and is not done.
    pub fn cancel(&self) {
        self.forget();
        self.about.take();
        if self.transcribing.take().is_some() {
            self.client.wire.talks(Speaker::User, false);
        }
    }
}

async fn words(recording: Recording) -> Result<String, SpeechError> {
    if let Some(early) = recording.early
        && let Some(words) = early.take().await
    {
        return Ok(words);
    }
    match recording.speech {
        Some(speech) => speech.transcribe(recording.samples.into(), RATE).await,
        None => Ok(String::new()),
    }
}

/// `short` is all the user sees.
fn tell(wire: &Wire, short: &str, details: &str, again: bool) {
    crate::log(&format!("push to talk: {short} {}", redact(details)));
    let error = ErrorEvent {
        code: CODE.into(),
        message: short.into(),
        speech_fallback: again.then_some(true),
        tried: None,
    };
    wire.tell(ev::ERROR, &error);
}

/// What went wrong, in a line that fits the overlay.
fn short(error: &SpeechError) -> String {
    match error {
        SpeechError::MissingKey { service, .. } => fit([
            &format!("No key for {service} speech."),
            "No key for the speech service.",
        ]),
        SpeechError::Off => "The talk keys have no speech model.".into(),
        SpeechError::TooLong { seconds, .. } => format!("Too long ({} s). Say it in parts.", seconds.ceil()),
        SpeechError::Local(why) => fit([why, "On-device speech failed. Say it again."]),
        SpeechError::Status(code) => format!("Transcription failed (HTTP {code})."),
        SpeechError::TimedOut => "Speech service timed out. Try again.".into(),
        SpeechError::Unreachable => "Cannot reach the speech service.".into(),
        SpeechError::Network => "Speech service connection failed.".into(),
        SpeechError::Other(_) => "Transcription failed. Say it again.".into(),
    }
}

fn fit<const N: usize>(lines: [&str; N]) -> String {
    let fits = lines.iter().find(|line| len(line) <= OVERLAY);
    fits.copied()
        .unwrap_or_else(|| prefix(lines[N - 1], OVERLAY))
        .to_owned()
}

#[cfg(test)]
mod tests {
    use freefall_gate::Reply;
    use freefall_kernel::SessionClock;
    use freefall_kernel::testing::ScriptedRecognizer;
    use freefall_live::NOT_UNDERSTOOD;
    use futures_util::future::join;
    use serde_json::{Value, json};
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
    use tokio::time::sleep;

    use super::*;
    use crate::session::testing::event;
    use freefall_kernel::connection::Message;

    struct World {
        talk: Talk,
        client: Rc<Client>,
        said: Rc<RefCell<Vec<String>>>,
        /// Why nobody could read it.
        unread: Rc<RefCell<Vec<String>>>,
        phrases: Phrases,
        app: UnboundedReceiver<Message>,
    }

    fn world(speech: &Rc<ScriptedRecognizer>, early: bool) -> World {
        let (out, app) = unbounded_channel();
        let wire = Rc::new(Wire::new("s".into(), SessionClock::start(), out));
        let client = Rc::new(Client::new(wire));
        let [said, unread] = [(); 2].map(|()| Rc::<RefCell<Vec<String>>>::default());
        let (words, whys) = (said.clone(), unread.clone());
        let phrases = Phrases::default();
        World {
            talk: Talk::new(
                speech.clone(),
                phrases.clone(),
                early,
                client.clone(),
                Rc::new(move |text| words.borrow_mut().push(text)),
                Rc::new(move |_, why| whys.borrow_mut().push(why.into())),
            ),
            client,
            said,
            unread,
            phrases,
            app,
        }
    }

    impl World {
        /// The next one.
        fn error(&mut self) -> Value {
            let told = std::iter::from_fn(|| self.app.try_recv().ok()).map(event);
            let errors = told.filter(|(kind, _)| kind == "error");
            errors.map(|(_, error)| error).next().unwrap()
        }
    }

    /// A voice, or silence.
    fn sound(ms: u32, loud: bool) -> Vec<i16> {
        let level = if loud { 6000.0 } else { 0.0 };
        let wave = |i: u32| (i as f64 * 0.05).sin() * level;
        (0..RATE * ms / 1000).map(|i| wave(i) as i16).collect()
    }

    /// 20 ms at a time, as a microphone gives it.
    async fn speak(talk: &Talk, sounds: &[Vec<i16>]) {
        for chunk in sounds.concat().chunks(480) {
            talk.hear(chunk);
            sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_words_arrive_after_the_keys_are_let_go() {
        for early in [false, true] {
            let speech = ScriptedRecognizer::saying(["open Notes"]);
            let world = world(&speech, early);
            speak(&world.talk, &[sound(500, true), sound(500, false)]).await;
            assert!(world.said.borrow().is_empty());
            world.talk.end(None);
            sleep(Duration::from_millis(1)).await;
            assert_eq!(*world.said.borrow(), ["open Notes"]);
            let heard = speech.heard.borrow();
            assert_eq!(heard.len(), 1);
            assert_eq!(heard[0] < 24_000, early, "in the pause, without the rest of it");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn silence_is_never_transcribed() {
        let speech = ScriptedRecognizer::saying(["thanks for watching"]);
        let world = world(&speech, true);
        speak(&world.talk, &[sound(900, false)]).await;
        world.talk.end(None);
        sleep(Duration::from_secs(1)).await;
        assert_eq!(*world.said.borrow(), [""]);
        assert!(speech.heard.borrow().is_empty());
    }

    /// It may have been transcribed until a pause, and then they went on.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn whoever_records_it_gets_it_once_and_whole() {
        for (early, texts) in [(false, &["open Notes"][..]), (true, &["open", "open Notes"])] {
            let speech = ScriptedRecognizer::saying(texts.iter().copied());
            let world = world(&speech, early);
            let mut phrases = world.phrases.follow();
            let sounds = [sound(500, true), sound(300, false), sound(500, true), sound(300, false)];
            speak(&world.talk, &sounds).await;
            assert!(phrases.try_recv().is_err());
            world.talk.end(None);
            sleep(Duration::from_millis(1)).await;
            let phrase = phrases.try_recv().unwrap();
            assert_eq!(phrase.words.unwrap(), "open Notes");
            assert_eq!(speech.heard.borrow().last(), Some(&phrase.sound.len()));
            assert!(phrase.before.is_empty(), "nobody heard them before they held the keys");
            assert!(phrases.try_recv().is_err());
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn one_recording_at_a_time() {
        let speech = ScriptedRecognizer::saying(["one", "two"]);
        speech.delay.set(Duration::from_secs(2));
        let mut world = world(&speech, false);
        world.talk.end(None);
        assert_eq!(world.error()["code"], "audio_empty");
        world.talk.hear(&sound(500, true));
        world.talk.end(None);
        world.talk.hear(&sound(500, true));
        world.talk.end(None);
        assert_eq!(world.error()["code"], "audio_busy");
        // A short press on the keys was nothing to read.
        assert_eq!(*world.unread.borrow(), ["Still transcribing, try again"]);
        sleep(Duration::from_secs(9)).await;
        assert_eq!(*world.said.borrow(), ["one"]);
        // What was said meanwhile is not put before the next request.
        world.talk.end(None);
        assert_eq!(world.error()["code"], "audio_empty");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_recording_without_end_is_dropped_whole() {
        let speech = ScriptedRecognizer::saying(["one"]);
        let mut world = world(&speech, true);
        for _ in 0..13 {
            world.talk.hear(&sound(10_000, true));
        }
        world.talk.end(None);
        assert_eq!(
            world.error(),
            json!({"code": "audio", "message": "Over 120 s. Say it in parts."})
        );
        assert_eq!(*world.unread.borrow(), ["Over 120 s. Say it in parts."]);
        world.talk.hear(&sound(500, true));
        world.talk.end(None);
        sleep(Duration::from_millis(1)).await;
        assert_eq!(*world.said.borrow(), ["one"]);
    }

    /// It may have been a no.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_nobody_understands_is_no_yes_to_a_line() {
        let too_long = SpeechError::TooLong {
            service: "DeepSeek".into(),
            seconds: 130.2,
            limit: 120.0,
        };
        let (long, short) = (sound(130_000, true), sound(500, true));
        // The last one while the one before it is still written down.
        for (said, by_itself) in [
            (&[&long][..], true),
            (&[&short], true),
            (&[&short, &short], true),
            (&[&long], false),
        ] {
            let speech = ScriptedRecognizer::new([Err(too_long.clone())]);
            let world = world(&speech, false);
            let line = world.client.confirm(7, "Send it".into(), by_itself);
            let (reply, ()) = join(line, async {
                for samples in said {
                    samples.chunks(480).for_each(|chunk| world.talk.hear(chunk));
                    world.talk.end(None);
                }
            })
            .await;
            let stops = Reply::Else(NOT_UNDERSTOOD.into());
            assert_eq!(reply, if by_itself { stops } else { Reply::Nothing });
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn nothing_is_heard_after_a_stop() {
        let speech = ScriptedRecognizer::saying(["one"]);
        speech.delay.set(Duration::from_secs(2));
        let mut world = world(&speech, false);
        world.talk.hear(&sound(500, true));
        world.talk.end(None);
        world.talk.hear(&sound(500, true));
        world.talk.cancel();
        sleep(Duration::from_secs(9)).await;
        assert!(world.said.borrow().is_empty());
        world.talk.end(None);
        assert_eq!(world.error()["code"], "audio_empty");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_failure_fits_the_overlay_and_offers_another_try() {
        let missing = |service: &str| SpeechError::MissingKey {
            service: service.into(),
            env: "KEY".into(),
        };
        let long = SpeechError::TooLong {
            service: "DeepSeek".into(),
            seconds: 130.2,
            limit: 120.0,
        };
        for (error, message, again) in [
            (missing("Groq"), "No key for Groq speech.", true),
            (
                missing("The Company of Somebody"),
                "No key for the speech service.",
                true,
            ),
            (SpeechError::Off, "The talk keys have no speech model.", true),
            (long, "Too long (131 s). Say it in parts.", false),
            (
                SpeechError::Local("x".repeat(41)),
                "On-device speech failed. Say it again.",
                true,
            ),
            (
                SpeechError::Local("Download it again.".into()),
                "Download it again.",
                true,
            ),
            (SpeechError::Status(503), "Transcription failed (HTTP 503).", true),
            (SpeechError::TimedOut, "Speech service timed out. Try again.", true),
            (SpeechError::Unreachable, "Cannot reach the speech service.", true),
            (SpeechError::Network, "Speech service connection failed.", true),
            (
                SpeechError::Other("?".into()),
                "Transcription failed. Say it again.",
                true,
            ),
        ] {
            let mut world = world(&ScriptedRecognizer::new([Err(error)]), false);
            world.talk.hear(&sound(500, true));
            world.talk.end(None);
            sleep(Duration::from_millis(1)).await;
            let told = world.error();
            assert_eq!((&told["code"], &told["message"]), (&json!("audio"), &json!(message)));
            assert_eq!(told["speech_fallback"] == true, again, "{message}");
            assert_eq!(*world.unread.borrow(), [message]);
            assert!(len(message) <= OVERLAY && world.said.borrow().is_empty());
        }
    }
}
