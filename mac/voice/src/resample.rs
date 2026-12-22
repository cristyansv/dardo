//! Sound at another rate, a buffer at a time, as if it had come in one.

use std::f64::consts::PI;

/// How many samples of the slower of the two rates weigh in on each side.
const REACH: f64 = 24.0;

/// How much of what the slower rate can hold is kept: the filter needs the
/// rest to fall off. What it left would come back as other tones.
const KEPT: f64 = 0.92;

/// The processor adds this many side by side.
const LANES: usize = 8;

pub struct Resampler {
    /// So many new samples for so many old ones.
    new: usize,
    old: usize,
    /// How much each old sample counts for a new one: a row for each place
    /// that a new one can have between two old ones.
    weights: Vec<f32>,
    width: usize,
    /// The old samples that new ones still need.
    sound: Vec<f32>,
    /// Where the next row begins in `sound`, in `new`ths of a sample.
    at: usize,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Resampler {
        let common = gcd(from, to);
        let (new, old) = ((to / common) as usize, (from / common) as usize);
        let ratio = f64::from(from) / f64::from(to);
        let half = ((REACH * ratio.max(1.0)).ceil() as usize).next_multiple_of(LANES / 2);
        // At the same rate nothing falls off, and every sample stays itself.
        let kept = if from == to { 1.0 } else { KEPT / ratio.max(1.0) };
        Resampler {
            new,
            old,
            weights: (0..new)
                .flat_map(|place| row(place as f64 / new as f64, half, kept))
                .collect(),
            width: 2 * half,
            sound: vec![0.0; half - 1],
            at: 0,
        }
    }

    pub fn feed(&mut self, sound: &[f32], into: &mut Vec<i16>) {
        self.sound.extend_from_slice(sound);
        while let Some(around) = self.sound.get(self.at / self.new..self.at / self.new + self.width) {
            let row = &self.weights[self.at % self.new * self.width..][..self.width];
            into.push(sample(weigh(around, row)));
            self.at += self.old;
        }
        let done = self.at / self.new;
        self.sound.drain(..done);
        self.at -= done * self.new;
    }

    /// The last samples, which waited for what comes after them.
    pub fn finish(mut self, into: &mut Vec<i16>) {
        self.feed(&vec![0.0; self.width / 2], into);
    }
}

/// `place`: of the new sample, from 0 to 1 between the two old ones in the
/// middle.
fn row(place: f64, half: usize, kept: f64) -> impl Iterator<Item = f32> {
    let weight = move |old: usize| {
        let away = old as f64 - (half - 1) as f64 - place;
        let turn = PI * away / half as f64;
        let window = 0.42 + 0.5 * turn.cos() + 0.08 * (2.0 * turn).cos();
        window * sinc(kept * away)
    };
    let all: f64 = (0..2 * half).map(weight).sum();
    (0..2 * half).map(move |old| (weight(old) / all) as f32)
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 { 1.0 } else { (PI * x).sin() / (PI * x) }
}

fn weigh(sound: &[f32], weights: &[f32]) -> f32 {
    let mut sums = [0.0; LANES];
    for (sound, weights) in sound.chunks_exact(LANES).zip(weights.chunks_exact(LANES)) {
        for ((sum, sound), weight) in sums.iter_mut().zip(sound).zip(weights) {
            *sum += sound * weight;
        }
    }
    sums.iter().sum()
}

/// Too loud stays as loud as it can be.
fn sample(value: f32) -> i16 {
    (value * 32_768.0).round() as i16
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATES: [u32; 9] = [8_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 96_000, 192_000];

    fn tone(hertz: f64, rate: u32, seconds: f64) -> Vec<f32> {
        let count = (f64::from(rate) * seconds) as usize;
        let turn = 2.0 * PI * hertz / f64::from(rate);
        (0..count).map(|at| (0.5 * (turn * at as f64).sin()) as f32).collect()
    }

    fn resampled(buffers: &[&[f32]], from: u32) -> Vec<i16> {
        let mut resampler = Resampler::new(from, 24_000);
        let mut new = Vec::new();
        for buffer in buffers {
            resampler.feed(buffer, &mut new);
        }
        resampler.finish(&mut new);
        new
    }

    /// What is left of a tone, away from its ends: 1 is all of it.
    fn left_of(hertz: f64, from: u32) -> f64 {
        let new = resampled(&[&tone(hertz, from, 0.5)], from);
        let middle = &new[1_000..new.len() - 1_000];
        let power: f64 = middle.iter().map(|&value| (f64::from(value) / 32_768.0).powi(2)).sum();
        (power / middle.len() as f64).sqrt() / (0.5 / 2f64.sqrt())
    }

    #[test]
    fn it_lasts_as_long_as_before() {
        for rate in RATES {
            let new = resampled(&[&tone(440.0, rate, 0.5)], rate);
            assert_eq!(new.len(), 12_000, "from {rate}");
        }
        assert_eq!(resampled(&[&[0.5]], 48_000).len(), 1);
        assert!(resampled(&[], 48_000).is_empty());
    }

    #[test]
    fn it_does_not_matter_how_it_comes() {
        for rate in RATES {
            let sound = tone(440.0, rate, 0.1);
            let in_one = resampled(&[&sound], rate);
            for size in [1, 7, 512, 1_000] {
                let buffers: Vec<_> = sound.chunks(size).collect();
                assert!(resampled(&buffers, rate) == in_one, "from {rate}, {size} at a time");
            }
        }
    }

    #[test]
    fn a_tone_stays_where_and_what_it_was() {
        for rate in RATES {
            let new = resampled(&[&tone(440.0, rate, 0.1)], rate);
            let same = tone(440.0, 24_000, 0.1);
            for (new, same) in new.iter().zip(&same).skip(100).take(2_200) {
                assert!((f32::from(*new) / 32_768.0 - same).abs() < 0.001, "from {rate}");
            }
        }
    }

    #[test]
    fn speech_keeps_all_its_tones() {
        for (hertz, rate) in [
            (100.0, 48_000),
            (4_000.0, 44_100),
            (8_000.0, 48_000),
            (9_000.0, 96_000),
            (6_500.0, 16_000),
        ] {
            let left = left_of(hertz, rate);
            assert!((0.99..1.01).contains(&left), "{left} of {hertz} Hz from {rate}");
        }
    }

    #[test]
    fn a_tone_too_high_does_not_come_back_as_another() {
        for (hertz, rate) in [
            (12_500.0, 48_000),
            (13_000.0, 44_100),
            (16_000.0, 48_000),
            (23_000.0, 48_000),
            (40_000.0, 96_000),
        ] {
            let left = left_of(hertz, rate);
            assert!(left < 0.001, "{left} of {hertz} Hz from {rate}");
        }
    }

    #[test]
    fn the_same_rate_changes_nothing() {
        let sound: Vec<f32> = (0..500i16).map(|at| f32::from(at * 60 - 15_000) / 32_768.0).collect();
        let same: Vec<i16> = (0..500).map(|at| at * 60 - 15_000).collect();
        assert_eq!(resampled(&[&sound], 24_000), same);
    }

    #[test]
    fn too_loud_is_cut_and_does_not_turn_over() {
        let loud = resampled(&[&[3.0; 400]], 24_000);
        let low = resampled(&[&[-3.0; 400]], 24_000);
        assert!(loud.iter().all(|&value| value == i16::MAX));
        assert!(low.iter().all(|&value| value == i16::MIN));
    }
}
