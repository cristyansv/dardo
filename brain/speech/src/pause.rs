//! Is the speaker still talking? Both push to talk and the live conversation
//! ask, to start their work in the pause at the end of a request.
//!
//! Talking again is judged more strictly than speech is found. A soft last
//! word ("... and close it", over a fan) is below the voice threshold but part
//! of the request, so only a sound as low as the room keeps a pause.

use std::mem::take;
use std::time::Duration;

use crate::audio::{SILENCE_DB, WINDOW, level, samples_in};
use crate::vad::{ABOVE_NOISE_DB, FAINTEST_DB, ROOM_DB};

/// So much quiet after some words, and the work on them begins. Every other
/// second there is as much between two words that belong together (measured):
/// then a transcription was in vain, which costs nothing but its time.
const PAUSE: Duration = Duration::from_millis(60);
/// Quiet is at most this far above the noise of the room, or at most this loud.
const QUIET_ABOVE_NOISE_DB: f64 = 6.0;
const QUIET_DB: f64 = SILENCE_DB + 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// Quiet for long enough after speech.
    Began,
    /// They went on, maybe softly.
    Broken,
}

#[derive(Debug)]
pub struct PauseWatch {
    rate: u32,
    /// In samples.
    window: usize,
    pause: usize,
    noise_db: f64,
    spoke: bool,
    /// Samples of quiet since the last sound.
    quiet: usize,
    paused: bool,
    /// Less than a window, kept for the next chunk.
    rest: Vec<i16>,
}

enum Sound {
    Voice,
    /// Under the voice threshold, above the room.
    Soft,
    Quiet,
}

impl PauseWatch {
    pub fn new(rate: u32) -> PauseWatch {
        PauseWatch::in_a_room(rate, ROOM_DB)
    }

    pub(crate) fn in_a_room(rate: u32, noise_db: f64) -> PauseWatch {
        PauseWatch {
            rate,
            window: samples_in(WINDOW, rate).max(1),
            pause: samples_in(PAUSE, rate),
            noise_db,
            spoke: false,
            quiet: 0,
            paused: false,
            rest: vec![],
        }
    }

    /// Since the last sound.
    pub fn quiet(&self) -> Duration {
        Duration::from_secs_f64(self.quiet as f64 / f64::from(self.rate))
    }

    /// What changed with this chunk. When a pause was broken and a new one
    /// began in it, that is `Began`.
    pub fn feed(&mut self, chunk: &[i16]) -> Option<Pause> {
        let mut sound = take(&mut self.rest);
        sound.extend_from_slice(chunk);
        let windows = sound.chunks_exact(self.window);
        self.rest = windows.remainder().to_vec();
        let mut change = None;
        for window in windows {
            match self.listen(window) {
                Sound::Voice => self.spoke = true,
                Sound::Soft if self.spoke => {}
                Sound::Soft | Sound::Quiet => {
                    self.quiet += window.len();
                    continue;
                }
            }
            self.quiet = 0;
            if take(&mut self.paused) {
                change = Some(Pause::Broken);
            }
        }
        if self.spoke && !self.paused && self.quiet >= self.pause {
            self.paused = true;
            change = Some(Pause::Began);
        }
        change
    }

    fn listen(&mut self, window: &[i16]) -> Sound {
        let db = level(window);
        if db > FAINTEST_DB.max(self.noise_db + ABOVE_NOISE_DB) {
            return Sound::Voice;
        }
        let soft = db > QUIET_DB.max(self.noise_db + QUIET_ABOVE_NOISE_DB);
        // Before any voice the noise follows the room freely (a fan that was
        // already on). After it only quiet moves it, so a soft last word does
        // not become the room.
        if !self.spoke || !soft {
            self.noise_db = 0.95 * self.noise_db + 0.05 * db;
        }
        if soft { Sound::Soft } else { Sound::Quiet }
    }
}

#[cfg(test)]
mod tests {
    use super::Pause::{Began, Broken};
    use super::*;
    use crate::testing::{fan, quiet, tone};

    const RATE: u32 = 24_000;

    fn speech(ms: u32) -> Vec<i16> {
        tone(RATE, ms, -18.0, 200.0)
    }

    /// The same level in every window, unlike a fan's.
    fn hum(ms: u32) -> Vec<i16> {
        tone(RATE, ms, -48.0, 200.0)
    }

    /// What the watch says, and after how many milliseconds.
    fn pauses(sounds: &[Vec<i16>]) -> Vec<(Pause, u32)> {
        let mut watch = PauseWatch::new(RATE);
        // 20 ms at a time.
        let chunks = sounds.concat();
        let chunks = chunks.chunks(480).enumerate();
        chunks
            .filter_map(|(i, chunk)| Some((watch.feed(chunk)?, (i as u32 + 1) * 20)))
            .collect()
    }

    #[test]
    fn quiet_after_speech_is_a_pause() {
        assert_eq!(pauses(&[speech(600), quiet(RATE, 1000)]), [(Began, 660)]);
        assert_eq!(pauses(&[speech(600), quiet(RATE, 40), speech(600)]), []);
        assert_eq!(pauses(&[quiet(RATE, 2000)]), []);
    }

    #[test]
    fn speech_breaks_a_pause_and_the_next_one_begins() {
        let sounds = [speech(600), quiet(RATE, 300), speech(400), quiet(RATE, 300)];
        assert_eq!(pauses(&sounds), [(Began, 660), (Broken, 940), (Began, 1380)]);
    }

    #[test]
    fn a_soft_last_word_is_still_the_request() {
        // Over a hum at -48, a request at -30 whose end is said at -40: under
        // the voice threshold the hum sets, but above the room.
        let request = tone(RATE, 800, -30.0, 200.0);
        let softly = tone(RATE, 600, -40.0, 200.0);
        let sounds = [hum(1000), request.clone(), hum(500), softly, hum(400)];
        assert_eq!(pauses(&sounds), [(Began, 1860), (Broken, 2340), (Began, 2980)]);
        // Without it the hum is the room, and so quiet enough.
        assert_eq!(pauses(&[hum(1000), request.clone(), hum(900)]), [(Began, 1860)]);
        assert_eq!(
            pauses(&[fan(RATE, 1000, -50.0), request.clone(), fan(RATE, 900, -50.0)]),
            [(Began, 1860)]
        );
        // In a quiet room, softer still.
        let whisper = tone(RATE, 500, -50.0, 200.0);
        let sounds = [quiet(RATE, 300), request, quiet(RATE, 400), whisper, quiet(RATE, 300)];
        assert_eq!(pauses(&sounds), [(Began, 1180), (Broken, 1540), (Began, 2080)]);
    }

    #[test]
    fn of_two_changes_in_one_chunk_the_last_counts() {
        let mut watch = PauseWatch::new(RATE);
        assert_eq!(watch.feed(&[speech(600), quiet(RATE, 300)].concat()), Some(Began));
        assert_eq!(watch.feed(&[speech(600), quiet(RATE, 300)].concat()), Some(Began));
        assert_eq!(watch.feed(&[]), None);
        assert_eq!(watch.feed(&[quiet(RATE, 300), speech(100)].concat()), Some(Broken));
    }
}
