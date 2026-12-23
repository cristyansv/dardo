//! Where a request starts and ends in an open microphone, by its loudness.
//!
//! A steady sound below the speech, such as a fan close to the microphone, is
//! not silence, so on its own it would hold a request open until it stops.
//! Speech rises and falls from syllable to syllable and a fan does not: a
//! sound that stays quiet and steady for `STEADY` ends the request too, and
//! counts as the room from then on.
//!
//! It falls within a word, too. The mouth is closed for a moment in "es-pera"
//! and "haz clic", and a request that began again after each of these would
//! begin in the middle of the word, or never.

use std::mem::take;
use std::time::Duration;

use freefall_kernel::speech::Samples;

use crate::audio::{NOTHING_DB, level, samples_in};
use crate::pause::PauseWatch;

/// Sound this long opens a request; a click does not.
const OPENS: Duration = Duration::from_millis(150);
/// It all comes within this time: no word took longer (measured).
const WITHIN: Duration = Duration::from_millis(600);
/// Kept from before the first sound, for the soft start of the first word.
const BEFORE: Duration = Duration::from_millis(240);
/// Less silence than this cut off words said after a short pause (measured).
pub const SHORTEST_SILENCE: Duration = Duration::from_millis(500);
/// Whoever reads a text aloud can go on for minutes.
const LONGEST: Duration = Duration::from_secs(120);
/// Speech is this far above the noise of the room, and never below this level.
pub(crate) const ABOVE_NOISE_DB: f64 = 12.0;
pub(crate) const FAINTEST_DB: f64 = -45.0;
/// A steady sound: this long, this far below the loudest speech, and never
/// more than this between its loudest and its softest moment.
const STEADY: Duration = Duration::from_millis(750);
const STEADY_BELOW_DB: f64 = 10.0;
const STEADY_WITHIN_DB: f64 = 6.0;
/// What a room sounds like until it is heard.
pub(crate) const ROOM_DB: f64 = -60.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Voice {
    Started,
    /// The whole utterance, with the moment before its first sound, but for what
    /// was forgotten.
    Ended(Samples),
}

#[derive(Debug)]
pub struct Vad {
    rate: u32,
    /// In samples.
    silence: usize,
    noise_db: f64,
    /// The loudest sound of this utterance.
    peak_db: f64,
    /// The utterance; between two, the last moment.
    samples: Vec<i16>,
    /// So many of the utterance came before them.
    forgotten: usize,
    state: State,
}

/// Lengths are in samples.
#[derive(Debug)]
enum State {
    Waiting(Start),
    /// It ends after so much `silence`.
    Open {
        quiet: usize,
        silence: usize,
        steady: Option<Steady>,
    },
}

/// Sound that may open a request.
#[derive(Debug, Default, Clone, Copy)]
struct Start {
    /// So much of it so far. Each moment without takes back half of its length,
    /// so that the next click does not count for this one.
    voiced: usize,
    /// The time since its first sound.
    length: usize,
}

#[derive(Debug, Clone, Copy)]
struct Steady {
    length: usize,
    low_db: f64,
    high_db: f64,
}

impl Vad {
    /// An utterance ends after `silence`, which is at least half a second.
    pub fn new(rate: u32, silence: Duration) -> Vad {
        Vad {
            rate,
            silence: samples_in(silence.max(SHORTEST_SILENCE), rate),
            noise_db: ROOM_DB,
            peak_db: NOTHING_DB,
            samples: vec![],
            forgotten: 0,
            state: State::Waiting(Start::default()),
        }
    }

    pub fn feed(&mut self, chunk: &[i16]) -> Option<Voice> {
        if chunk.is_empty() {
            return None;
        }
        self.samples.extend_from_slice(chunk);
        let db = level(chunk);
        let is_voice = db > FAINTEST_DB.max(self.noise_db + ABOVE_NOISE_DB);
        if is_voice {
            self.peak_db = self.peak_db.max(db);
        }
        match &mut self.state {
            State::Waiting(start) => {
                *start = start.with(chunk.len(), is_voice);
                if !is_voice {
                    self.noise_db = 0.95 * self.noise_db + 0.05 * db;
                }
                let kept = samples_in(BEFORE, self.rate) + start.length;
                self.samples.drain(..self.samples.len().saturating_sub(kept));
                let opens = start.voiced >= samples_in(OPENS, self.rate);
                if !opens && start.length >= samples_in(WITHIN, self.rate) {
                    *start = Start::default();
                }
                if start.voiced == 0 {
                    self.peak_db = NOTHING_DB;
                }
                if !opens {
                    return None;
                }
                self.state = State::Open {
                    quiet: 0,
                    silence: self.silence,
                    steady: None,
                };
                Some(Voice::Started)
            }
            State::Open { quiet, silence, steady } => {
                if is_voice {
                    (*quiet, *silence) = (0, self.silence);
                    *steady = (db <= self.peak_db - STEADY_BELOW_DB).then(|| Steady::with(*steady, db, chunk.len()));
                } else {
                    *quiet += chunk.len();
                }
                let fan = steady.filter(|run| run.length >= samples_in(STEADY, self.rate));
                if let Some(fan) = fan {
                    self.noise_db = self.noise_db.max(fan.high_db);
                }
                let too_long = self.forgotten + self.samples.len() >= samples_in(LONGEST, self.rate);
                if fan.is_none() && *quiet < *silence && !too_long {
                    return None;
                }
                let all = take(&mut self.samples);
                self.end();
                Some(Voice::Ended(all.into()))
            }
        }
    }

    /// What was said so far cannot be all of it: this time, the utterance ends
    /// only after so much `silence`. Once they go on, it is as before.
    pub fn wait(&mut self, longer: Duration) {
        if let State::Open { silence, .. } = &mut self.state {
            *silence = samples_in(longer, self.rate);
        }
    }

    /// What was said so far is all of it, whether it is silent now or not.
    pub fn end(&mut self) {
        self.state = State::Waiting(Start::default());
        self.peak_db = NOTHING_DB;
        self.samples.clear();
        self.forgotten = 0;
    }

    /// Nobody needs the first `samples` of this utterance any more. It goes on.
    pub fn forget(&mut self, samples: usize) {
        self.samples.drain(..samples);
        self.forgotten += samples;
    }

    /// What was said so far in the utterance that is open, but for what was
    /// forgotten; empty between two.
    pub fn utterance(&self) -> &[i16] {
        match self.state {
            State::Waiting(_) => &[],
            State::Open { .. } => &self.samples,
        }
    }

    /// Watches the utterance that just started for a pause. It knows the noise
    /// of the room already, so a fan is not taken for speech.
    pub fn pause_watch(&self) -> PauseWatch {
        PauseWatch::in_a_room(self.rate, self.noise_db)
    }
}

impl Start {
    fn with(self, length: usize, is_voice: bool) -> Start {
        let voiced = if is_voice {
            self.voiced + length
        } else {
            self.voiced.saturating_sub(length / 2)
        };
        match voiced {
            0 => Start::default(),
            _ => Start {
                voiced,
                length: self.length + length,
            },
        }
    }
}

impl Steady {
    /// The run goes on with one more chunk, or a new one starts with it.
    fn with(run: Option<Steady>, db: f64, length: usize) -> Steady {
        let longer = run.map(|run| Steady {
            length: run.length + length,
            low_db: run.low_db.min(db),
            high_db: run.high_db.max(db),
        });
        longer
            .filter(|run| run.high_db - run.low_db <= STEADY_WITHIN_DB)
            .unwrap_or(Steady {
                length,
                low_db: db,
                high_db: db,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{fan, hiss, quiet, recorded, syllables, tone};

    const RATE: u32 = 16_000;
    /// The clients send 40 ms at a time.
    const CHUNK: usize = 640;

    fn vad() -> Vad {
        Vad::new(RATE, Duration::from_millis(500))
    }

    fn speech(ms: u32) -> Vec<i16> {
        tone(RATE, ms, -15.0, 220.0)
    }

    /// The samples heard when an utterance started (`None`) or ended (its length).
    fn edges(vad: &mut Vad, sounds: &[Vec<i16>]) -> Vec<(usize, Option<usize>)> {
        let mut edges = vec![];
        for (i, chunk) in sounds.concat().chunks(CHUNK).enumerate() {
            match vad.feed(chunk) {
                Some(Voice::Started) => edges.push(((i + 1) * CHUNK, None)),
                Some(Voice::Ended(said)) => edges.push(((i + 1) * CHUNK, Some(said.len()))),
                None => {}
            }
        }
        edges
    }

    // The next four tests hold still when an utterance begins and ends, in
    // samples.

    #[test]
    fn an_utterance_ends_after_silence_and_keeps_the_moment_before_it() {
        let sounds = [quiet(RATE, 1000), speech(1000), quiet(RATE, 1000)];
        assert_eq!(edges(&mut vad(), &sounds), [(18_560, None), (40_320, Some(28_160))]);
    }

    #[test]
    fn a_word_is_kept_from_its_first_sound_on_when_the_mouth_closes_in_it() {
        let kept = |word: &[Vec<i16>]| {
            let sounds = [&[quiet(RATE, 1000)], word, &[quiet(RATE, 1000)]].concat();
            edges(&mut vad(), &sounds)[1].1
        };
        let closed = |ms| quiet(RATE, ms);
        for word in [
            &[speech(120), closed(80), speech(400)][..],
            &[speech(120), closed(80), speech(80), closed(80), speech(240)],
            // No sound of "haz clic" is long enough by itself.
            &[
                speech(80),
                closed(80),
                speech(80),
                closed(80),
                speech(80),
                closed(120),
                speech(80),
            ],
        ] {
            assert_eq!(kept(word), kept(&[speech(600)]));
        }
    }

    #[test]
    fn clicks_do_not_open_a_request_however_many_there_are() {
        let keys = || [speech(40), quiet(RATE, 80)].concat().repeat(100);
        assert_eq!(edges(&mut vad(), &[keys()]), []);
        // After a longer sound they are never enough, and never nothing.
        let mut vad = vad();
        assert_eq!(edges(&mut vad, &[speech(120), quiet(RATE, 80), keys()]), []);
        let sounds = [speech(1000), quiet(RATE, 1000)];
        let and_no_key = Some(28_160);
        assert_eq!(edges(&mut vad, &sounds), [(2560, None), (24_320, and_no_key)]);
    }

    #[test]
    fn a_fan_after_speech_ends_the_utterance() {
        let mut vad = vad();
        let sounds = [quiet(RATE, 300), speech(1000), fan(RATE, 4020, -35.0)];
        assert_eq!(edges(&mut vad, &sounds), [(7040, None), (33_280, Some(32_640))]);
        // The fan is the room now: a request over it starts and ends again.
        let sounds = [speech(1000), fan(RATE, 2000, -35.0)];
        assert_eq!(edges(&mut vad, &sounds), [(2560, None), (24_320, Some(28_160))]);
    }

    #[test]
    fn soft_speech_is_not_taken_for_a_fan() {
        // A loud word, then softer ones that rise and fall like syllables.
        let sounds = [
            quiet(RATE, 300),
            speech(500),
            syllables(RATE, 1500, -29.0),
            quiet(RATE, 1000),
        ];
        assert_eq!(edges(&mut vad(), &sounds), [(7040, None), (45_440, Some(44_800))]);
        // As steady as a fan, but as loud as the speech: a held vowel.
        let sounds = [quiet(RATE, 300), speech(2000), quiet(RATE, 1000)];
        assert_eq!(edges(&mut vad(), &sounds), [(7040, None), (45_440, Some(44_800))]);
    }

    #[test]
    fn nobody_talks_for_longer_than_two_minutes() {
        let second = RATE as usize;
        let sounds = |seconds: u32| [syllables(RATE, seconds * 1000, -15.0)];
        let mut vad = vad();
        assert_eq!(edges(&mut vad, &sounds(100)), [(2560, None)]);
        vad.forget(90 * second);
        assert_eq!(
            edges(&mut vad, &sounds(21)),
            [(20 * second, Some(30 * second)), (20 * second + 2560, None)]
        );
        // The next one can be as long.
        assert_eq!(edges(&mut vad, &sounds(118)), []);
        assert_eq!(edges(&mut vad, &sounds(2))[0], (second, Some(120 * second)));
    }

    #[test]
    fn an_empty_chunk_changes_nothing() {
        let mut vad = Vad::new(1000, Duration::from_millis(500));
        let loud = [0x2000; 80];
        assert_eq!(vad.feed(&loud), None);
        assert_eq!(vad.feed(&[]), None);
        assert!(vad.utterance().is_empty());
        assert_eq!(vad.feed(&loud), Some(Voice::Started));
        assert_eq!(vad.feed(&[]), None);
        assert_eq!(vad.utterance(), [0x2000; 160]);
    }

    #[test]
    fn half_a_second_is_the_shortest_silence() {
        let mut hasty = Vad::new(RATE, Duration::from_millis(200));
        assert_eq!(
            edges(&mut hasty, &[speech(1000), quiet(RATE, 300), speech(500)]),
            [(2560, None)]
        );
    }

    #[test]
    fn who_has_not_finished_gets_more_silence_until_they_go_on() {
        let mut vad = vad();
        let longer = Duration::from_millis(1000);
        vad.wait(longer);
        assert_eq!(edges(&mut vad, &[speech(1000), quiet(RATE, 280)]), [(2560, None)]);
        vad.wait(longer);
        assert_eq!(edges(&mut vad, &[quiet(RATE, 600), speech(1000)]), []);
        assert_eq!(edges(&mut vad, &[quiet(RATE, 480)]), []);
        assert_eq!(edges(&mut vad, &[quiet(RATE, 40)])[0].0, 640);
        // They do not go on.
        assert_eq!(edges(&mut vad, &[speech(1000), quiet(RATE, 280)]), [(2560, None)]);
        vad.wait(longer);
        assert_eq!(edges(&mut vad, &[quiet(RATE, 680)]), []);
        assert_eq!(edges(&mut vad, &[quiet(RATE, 40)])[0].0, 640);
    }

    #[test]
    fn a_pause_is_seen_over_a_fan_the_room_had_before() {
        let mut vad = vad();
        let room = fan(RATE, 10_000, -48.0);
        assert_eq!(edges(&mut vad, &[room.clone(), speech(400)]), [(162_560, None)]);
        let mut watch = vad.pause_watch();
        assert_eq!(
            watch.feed(&[&speech(400), &room[..4800]].concat()),
            Some(crate::Pause::Began)
        );
    }

    #[test]
    fn recorded_speech_with_pauses_ends_after_its_last_sound() {
        for name in ["en_open_type", "fr_open_type", "ar_open_type", "en_stop"] {
            let clip = recorded(name);
            let last = clip.chunks(320).rposition(|c| level(c) > -40.0).unwrap() * 320;
            let sound = [clip, quiet(RATE, 1500)].concat();
            let noise = hiss(sound.len() as u32).map(|x| (30.0 * x) as i16);
            let noisy = sound.iter().zip(noise).map(|(x, n)| x.saturating_add(n)).collect();
            let edges = edges(&mut vad(), &[noisy]);
            assert!(
                matches!(edges[..], [(_, None), (end, Some(_))] if end > last),
                "{name}: {edges:?}, {last}"
            );
        }
    }
}
