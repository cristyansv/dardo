//! What every speech model here hears: how loud 128 bands of pitch are, a
//! hundred times a second. The numbers follow NVIDIA NeMo's front end, which
//! both Parakeet and Cohere's encoder were trained with.

use std::f64::consts::PI;
use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};

pub(super) const RATE: u32 = 16_000;
pub(super) const BANDS: usize = 128;
/// Samples from one row to the next.
pub(super) const HOP: usize = 160;
const WINDOW: usize = 400;
const FFT: usize = 512;
const BINS: usize = FFT / 2 + 1;
/// Lifts the high tones.
const PRE_EMPHASIS: f32 = 0.97;
/// Keep silence finite.
const LOG_GUARD: f32 = 1.0 / (1 << 24) as f32;
const DEVIATION_GUARD: f64 = 1e-5;

pub(super) struct Mel {
    window: [f32; WINDOW],
    bands: Vec<Band>,
    fft: Arc<dyn RealToComplex<f32>>,
}

/// A triangle over a few neighbouring frequencies.
struct Band {
    first: usize,
    weights: Vec<f32>,
}

impl Mel {
    pub fn new() -> Mel {
        Mel {
            window: std::array::from_fn(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / (WINDOW - 1) as f64).cos()) as f32),
            bands: bands(),
            fft: RealFftPlanner::new().plan_fft_forward(FFT),
        }
    }

    /// `BANDS` numbers for every `HOP` samples, each band with mean 0 and
    /// deviation 1 over the recording, and one empty row at the end.
    pub fn rows(&self, wave: &[f32]) -> Vec<f32> {
        let rows = wave.len() / HOP;
        // Half a window of silence on each side centres a row on its first sample.
        let mut padded = vec![0.0; WINDOW + wave.len()];
        let mut last = 0.0;
        for (slot, sample) in padded[WINDOW / 2..].iter_mut().zip(wave) {
            *slot = sample - PRE_EMPHASIS * last;
            last = *sample;
        }
        let mut out = vec![0.0; (rows + 1) * BANDS];
        let mut frame = self.fft.make_input_vec();
        let mut spectrum = self.fft.make_output_vec();
        let mut scratch = self.fft.make_scratch_vec();
        let mut power = [0.0; BINS];
        for (row, out) in out.chunks_exact_mut(BANDS).take(rows).enumerate() {
            frame.fill(0.0);
            for ((slot, sample), weight) in frame.iter_mut().zip(&padded[row * HOP..]).zip(&self.window) {
                *slot = sample * weight;
            }
            self.fft
                .process_with_scratch(&mut frame, &mut spectrum, &mut scratch)
                .expect("the buffers were made for this transform");
            for (power, bin) in power.iter_mut().zip(&spectrum) {
                *power = bin.norm_sqr();
            }
            for (out, band) in out.iter_mut().zip(&self.bands) {
                let sum: f32 = band.weights.iter().zip(&power[band.first..]).map(|(w, p)| w * p).sum();
                *out = (sum + LOG_GUARD).ln();
            }
        }
        normalize(&mut out[..rows * BANDS]);
        out
    }
}

fn normalize(out: &mut [f32]) {
    let rows = (out.len() / BANDS) as f64;
    let mut mean = [0f64; BANDS];
    for row in out.chunks_exact(BANDS) {
        for (sum, x) in mean.iter_mut().zip(row) {
            *sum += f64::from(*x);
        }
    }
    mean = mean.map(|sum| sum / rows);
    let mut deviation = [0f64; BANDS];
    for row in out.chunks_exact(BANDS) {
        for ((sum, x), mean) in deviation.iter_mut().zip(row).zip(&mean) {
            *sum += (f64::from(*x) - mean).powi(2);
        }
    }
    deviation = deviation.map(|sum| (sum / (rows - 1.0)).sqrt() + DEVIATION_GUARD);
    for row in out.chunks_exact_mut(BANDS) {
        for ((x, mean), deviation) in row.iter_mut().zip(&mean).zip(&deviation) {
            *x = ((f64::from(*x) - mean) / deviation) as f32;
        }
    }
}

/// Evenly spaced on the mel scale from 0 Hz to half the rate, each weighted
/// so that a wide band counts no more than a narrow one (Slaney's scale, as
/// in librosa).
fn bands() -> Vec<Band> {
    let top = f64::from(RATE) / 2.0;
    let edges: Vec<f64> = (0..BANDS + 2)
        .map(|i| hertz(mel(top) * i as f64 / (BANDS + 1) as f64))
        .collect();
    let bin = |i: usize| top * i as f64 / (BINS - 1) as f64;
    edges
        .windows(3)
        .map(|edge| {
            let &[low, peak, high] = edge else {
                unreachable!("windows of three")
            };
            let weight = |hz: f64| ((hz - low) / (peak - low)).min((high - hz) / (high - peak)) * 2.0 / (high - low);
            let inside = |i: &usize| weight(bin(*i)) > 0.0;
            let first = (0..BINS).find(inside).unwrap_or(0);
            Band {
                first,
                weights: (first..BINS)
                    .take_while(inside)
                    .map(|i| weight(bin(i)) as f32)
                    .collect(),
            }
        })
        .collect()
}

/// Straight up to 1000 Hz, then each step multiplies the frequency by the
/// 27th root of 6.4.
const LINEAR_HZ: f64 = 200.0 / 3.0;
const LOG_FROM_HZ: f64 = 1000.0;
const LOG_FROM_MEL: f64 = LOG_FROM_HZ / LINEAR_HZ;

fn log_step() -> f64 {
    6.4_f64.ln() / 27.0
}

fn mel(hz: f64) -> f64 {
    if hz < LOG_FROM_HZ {
        hz / LINEAR_HZ
    } else {
        LOG_FROM_MEL + (hz / LOG_FROM_HZ).ln() / log_step()
    }
}

fn hertz(mel: f64) -> f64 {
    if mel < LOG_FROM_MEL {
        mel * LINEAR_HZ
    } else {
        LOG_FROM_HZ * ((mel - LOG_FROM_MEL) * log_step()).exp()
    }
}

#[cfg(test)]
mod tests {
    use super::super::noise::Noise;
    use super::*;

    /// 0.75 s of a rising tone with a little noise, then silence.
    fn sweep() -> Vec<f32> {
        let mut seed: u32 = 1;
        let sample = |i| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31);
            let t = f64::from(i) / 16_000.0;
            let hiss = 0.01 * (f64::from(seed) / f64::from(1 << 30) - 1.0);
            let loud = 0.3 * (2.0 * PI * (100.0 * t + 1900.0 * t * t)).sin() + hiss;
            let pcm = if i < 12_000 { (32_767.0 * loud) as i16 } else { 0 };
            f32::from(pcm) / 32_768.0
        };
        (0..16_000).map(sample).collect()
    }

    /// Bands 0, 5, 40, 90 and 127 of some rows.
    type Rows = [(usize, [f32; 5]); 6];

    /// The values below have four decimals; the rest is rounding on the way.
    fn assert_close(rows: &[f32], expected: Rows) {
        assert_eq!(rows.len(), 101 * BANDS);
        for (row, bands) in expected {
            for (band, value) in [0, 5, 40, 90, 127].into_iter().zip(bands) {
                let got = rows[row * BANDS + band];
                assert!((got - value).abs() < 2e-4, "row {row}, band {band}: {got}, not {value}");
            }
        }
        assert!(rows[100 * BANDS..].iter().all(|x| *x == 0.0));
    }

    #[test]
    fn the_rows_are_the_ones_parakeet_was_exported_with() {
        // onnx-asr 0.13, NemoPreprocessorNumpy("nemo128").
        assert_close(
            &Mel::new().rows(&sweep()),
            [
                (0, [6.4974, 3.936, -0.0301, 0.2029, 0.4329]),
                (25, [-0.2461, 0.1169, 2.2793, 0.5105, 0.6456]),
                (50, [0.3514, 0.17, 0.2215, 0.1443, 0.5355]),
                (74, [0.1929, 0.1357, -0.2964, 1.2016, 0.6078]),
                (75, [0.5989, 0.1306, 0.6436, 2.335, 1.0193]),
                (99, [-0.7114, -0.8376, -1.3063, -1.7499, -1.8005]),
            ],
        );
    }

    #[test]
    fn the_rows_are_the_ones_cohere_was_trained_with() {
        // The model's own front end, with its faint noise.
        let noise = Noise::new();
        let wave = sweep()
            .into_iter()
            .zip(noise.series(16_000))
            .map(|(x, n)| x + 1e-5 * n)
            .collect::<Vec<f32>>();
        assert_close(
            &Mel::new().rows(&wave),
            [
                (0, [6.4976, 3.936, -0.0309, 0.2028, 0.4326]),
                (25, [-0.2452, 0.1159, 2.2795, 0.5098, 0.6461]),
                (50, [0.3511, 0.1696, 0.2215, 0.1416, 0.5358]),
                (74, [0.1916, 0.1363, -0.2973, 1.2026, 0.6083]),
                (90, [-0.7114, -0.8376, -1.3053, -1.7502, -1.7993]),
                (99, [-0.7114, -0.8376, -1.3062, -1.7441, -1.7904]),
            ],
        );
    }

    #[test]
    fn the_bands_are_the_ones_librosa_makes() {
        let bands = bands();
        // librosa.filters.mel(sr=16000, n_fft=512, n_mels=128): 504 weights.
        assert_eq!(bands.iter().map(|b| b.weights.len()).sum::<usize>(), 504);
        let highest = bands.iter().flat_map(|b| &b.weights).fold(0f32, |a, b| a.max(*b));
        assert!((highest - 0.042_366_073).abs() < 1e-6, "{highest}");
    }
}
