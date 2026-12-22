//! Where a request starts and ends in an open microphone, by its loudness.
//!
//! A steady sound below the speech, such as a fan close to the microphone, is
//! not silence, so on its own it would hold a request open until it stops.
//! Speech rises and falls from syllable to syllable and a fan does not: a
//! sound that stays quiet and steady for `STEADY` ends the request too, and
//! counts as the room from then on.

use std::mem::take;
use std::time::Duration;

use freefall_kernel::speech::Samples;

use crate::audio::{NOTHING_DB, level, samples_in};
use crate::pause::PauseWatch;

/// Sound this long opens a request; a click does not.
const OPENS: Duration = Duration::from_millis(150);
/// Kept from before that, for the soft start of the first word.
const BEFORE: Duration = Duration::from_millis(400);
/// Less silence than this cut off words said after a short pause (measured).
const SHORTEST_SILENCE: Duration = Duration::from_millis(500);
/// Whoever reads a text aloud can go on for minutes. A sound that never ends is
/// no request.
const LONGEST: Duration = Duration::from_secs(120);
/// So much at most is transcribed at once: the words are wanted in the pause
/// that follows them.
const PART: Duration = Duration::from_secs(20);
/// A part ends after this in the longest quiet moment, so that no word is cut
/// in two and most sentences are not either.
const PART_ENDS_AFTER: Duration = Duration::from_secs(10);
/// So much of a part comes again at the start of the next one, to join them.
pub const AGAIN: Duration = Duration::from_secs(4);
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
    /// The next part of an utterance that goes on. What follows begins with the
    /// last [`AGAIN`] of it.
    Part(Samples),
    /// The rest of it: all when it has no parts, with the moment before its
    /// first sound.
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
    /// Of this utterance, in the parts that are handed over.
    gone: usize,
    /// The rest of the utterance; between two, the last moment.
    samples: Vec<i16>,
    state: State,
}

/// Lengths are in samples.
#[derive(Debug)]
enum State {
    Waiting {
        voiced: usize,
    },
    Open {
        quiet: usize,
        steady: Option<Steady>,
        lull: Lull,
    },
}

/// The longest quiet moment in which the next part can end.
#[derive(Debug, Clone, Copy, Default)]
struct Lull {
    length: usize,
    end: usize,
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
            gone: 0,
            samples: vec![],
            state: State::Waiting { voiced: 0 },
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
            State::Waiting { voiced } => {
                if is_voice {
                    *voiced += chunk.len();
                } else {
                    *voiced = 0;
                    self.peak_db = NOTHING_DB;
                    self.noise_db = 0.95 * self.noise_db + 0.05 * db;
                }
                let opens = *voiced >= samples_in(OPENS, self.rate);
                let old = self.samples.len().saturating_sub(samples_in(BEFORE, self.rate));
                self.samples.drain(..old);
                if !opens {
                    return None;
                }
                self.state = State::Open {
                    quiet: 0,
                    steady: None,
                    lull: Lull::default(),
                };
                Some(Voice::Started)
            }
            State::Open { quiet, steady, lull } => {
                if is_voice {
                    *quiet = 0;
                    *steady = (db <= self.peak_db - STEADY_BELOW_DB).then(|| Steady::with(*steady, db, chunk.len()));
                } else {
                    *quiet += chunk.len();
                    let all = self.samples.len();
                    let length = all.saturating_sub(samples_in(PART_ENDS_AFTER, self.rate)).min(*quiet);
                    if length > lull.length {
                        *lull = Lull { length, end: all };
                    }
                }
                let fan = steady.filter(|run| run.length >= samples_in(STEADY, self.rate));
                if let Some(fan) = fan {
                    self.noise_db = self.noise_db.max(fan.high_db);
                }
                let too_long = self.gone + self.samples.len() >= samples_in(LONGEST, self.rate);
                if fan.is_some() || *quiet >= self.silence || too_long {
                    let rest = take(&mut self.samples);
                    self.end();
                    return Some(Voice::Ended(rest.into()));
                }
                if self.samples.len() < samples_in(PART, self.rate) {
                    return None;
                }
                let cut = match take(lull) {
                    Lull { length: 0, .. } => self.samples.len(),
                    Lull { length, end } => end - length / 2,
                };
                let part = self.samples[..cut].into();
                let gone = cut - samples_in(AGAIN, self.rate);
                self.samples.drain(..gone);
                self.gone += gone;
                Some(Voice::Part(part))
            }
        }
    }

    /// What was said so far is all of it, whether it is silent now or not.
    pub fn end(&mut self) {
        self.state = State::Waiting { voiced: 0 };
        self.peak_db = NOTHING_DB;
        self.gone = 0;
        self.samples.clear();
    }

    /// What was said so far in the utterance that is open, but for its parts;
    /// empty between two.
    pub fn utterance(&self) -> &[i16] {
        match self.state {
            State::Waiting { .. } => &[],
            State::Open { .. } => &self.samples,
        }
    }

    /// Watches the utterance that just started for a pause. It knows the noise
    /// of the room already, so a fan is not taken for speech.
    pub fn pause_watch(&self) -> PauseWatch {
        PauseWatch::in_a_room(self.rate, self.noise_db)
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

    /// The samples heard when an utterance started (`None`) or ended (the length
    /// of its last part).
    fn edges(vad: &mut Vad, sounds: &[Vec<i16>]) -> Vec<(usize, Option<usize>)> {
        let mut edges = vec![];
        for (i, chunk) in sounds.concat().chunks(CHUNK).enumerate() {
            match vad.feed(chunk) {
                Some(Voice::Started) => edges.push(((i + 1) * CHUNK, None)),
                Some(Voice::Ended(said)) => edges.push(((i + 1) * CHUNK, Some(said.len()))),
                Some(Voice::Part(_)) | None => {}
            }
        }
        edges
    }

    /// How many milliseconds were heard when a part was handed over, and how
    /// long it is. Its end is in the next one, too.
    fn parts(vad: &mut Vad, sounds: &[Vec<i16>]) -> Vec<(usize, usize)> {
        let ms = |samples: usize| samples * 1000 / RATE as usize;
        let sounds = sounds.concat();
        let parts = sounds.chunks(CHUNK).enumerate().filter_map(|(i, chunk)| {
            let Some(Voice::Part(part)) = vad.feed(chunk) else {
                return None;
            };
            let heard = (i + 1) * CHUNK;
            let rest = &sounds[heard - vad.utterance().len()..heard];
            assert_eq!(vad.utterance(), rest);
            let again = samples_in(AGAIN, RATE);
            assert_eq!(part[part.len() - again..], rest[..again]);
            Some((ms(heard), ms(part.len())))
        });
        parts.collect()
    }

    // The next four tests hold still when an utterance begins and ends, in
    // samples.

    #[test]
    fn an_utterance_ends_after_silence_and_keeps_the_moment_before_it() {
        let sounds = [quiet(RATE, 1000), speech(1000), quiet(RATE, 1000)];
        assert_eq!(edges(&mut vad(), &sounds), [(18_560, None), (40_320, Some(28_160))]);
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
    fn a_long_utterance_is_handed_over_in_parts_that_end_in_a_quiet_moment() {
        let words = |ms| syllables(RATE, ms, -15.0);
        // The first pause comes too soon, and the third one is short. Then they
        // never rest.
        let long = [
            words(9000),
            quiet(RATE, 400),
            words(4000),
            quiet(RATE, 200),
            words(3000),
            quiet(RATE, 120),
            words(14_000),
            quiet(RATE, 1000),
        ];
        assert_eq!(parts(&mut vad(), &long), [(20_000, 13_500), (29_520, 20_020)]);
        assert_eq!(edges(&mut vad(), &long).len(), 2, "it is one utterance");
    }

    #[test]
    fn nobody_talks_for_longer_than_two_minutes() {
        let sounds = [speech(150_000), quiet(RATE, 1000)];
        let ends: Vec<_> = edges(&mut vad(), &sounds).into_iter().map(|(at, _)| at).collect();
        let second = RATE as usize;
        assert_eq!(ends, [2560, 120 * second, 120 * second + 2560, 150 * second + 8320]);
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
