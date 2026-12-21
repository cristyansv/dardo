//! Sums on samples: how loud they are, how long they last, and the same
//! sound at another rate.

use std::time::Duration;

/// The level of digital silence.
pub(crate) const NOTHING_DB: f64 = -120.0;
/// Digital or near silence. Far below speech from any microphone (about -40
/// to -15), so a quiet speaker still gets through.
pub(crate) const SILENCE_DB: f64 = -55.0;
/// One look at the level: long enough for the lowest voice, shorter than a syllable.
pub(crate) const WINDOW: Duration = Duration::from_millis(30);

/// The level in decibels under the loudest sound there is (dBFS).
pub(crate) fn level(samples: &[i16]) -> f64 {
    let energy: i64 = samples.iter().map(|x| i64::from(*x).pow(2)).sum();
    if energy == 0 {
        return NOTHING_DB;
    }
    20.0 * ((energy as f64 / samples.len() as f64).sqrt() / 32_768.0).log10()
}

pub(crate) fn samples_in(time: Duration, rate: u32) -> usize {
    (u128::from(rate) * time.as_millis() / 1000) as usize
}

pub(crate) fn seconds(samples: &[i16], rate: u32) -> f64 {
    samples.len() as f64 / f64::from(rate.max(1))
}

/// The same sound at another rate, on straight lines between the samples:
/// good enough for speech. The numbers are levels of 16-bit samples.
pub(crate) fn resampled(samples: &[i16], from: u32, to: u32) -> impl Iterator<Item = f64> {
    let count = samples.len() as u64 * u64::from(to) / u64::from(from.max(1));
    let at = move |i: usize| f64::from(samples[i.min(samples.len() - 1)]);
    (0..count).map(move |i| {
        let place = (i * u64::from(from)) as f64 / f64::from(to);
        let before = place as usize;
        at(before) + (at(before + 1) - at(before)) * (place - before as f64)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_are_under_the_loudest_sound() {
        assert_eq!(level(&[]), NOTHING_DB);
        assert_eq!(level(&[0; 480]), NOTHING_DB);
        assert!((level(&[8192; 480]) + 12.041_199_826_559_248).abs() < 1e-12);
        assert_eq!(level(&[i16::MIN; 480]), 0.0);
    }

    #[test]
    fn every_length_comes_to_the_right_samples_at_another_rate() {
        let samples = [-32_768, -4, -1, 32_767, 3, 4, -9, -32_768, 32_767, 8, 5, -2];
        for (from, to, expected) in [
            (48_000, 16_000, vec![-32_768, 32_767, -9, 8]),
            (48_000, 24_000, vec![-32_768, -1, 3, -9, 32_767, 5]),
            // The averages hold negative halves, positive halves and opposite extremes.
            (24_000, 16_000, vec![-32_768, -2, 32_767, 3, -9, 0, 8, 1]),
            (16_000, 16_000, samples.to_vec()),
        ] {
            for len in 0..=samples.len() {
                let got: Vec<i16> = resampled(&samples[..len], from, to).map(|x| x as i16).collect();
                assert_eq!(
                    got,
                    expected[..len * to as usize / from as usize],
                    "{len} samples, {from} to {to}"
                );
            }
        }
        // Past the last sample there is nothing to draw a line to.
        assert_eq!(
            resampled(&[0, 100, 200], 8_000, 16_000).collect::<Vec<_>>(),
            [0.0, 50.0, 100.0, 150.0, 200.0, 200.0]
        );
    }
}
