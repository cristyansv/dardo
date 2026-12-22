//! The faint noise Cohere's model expects under a recording (dither): the
//! same numbers as NumPy's `default_rng(seed).standard_normal(n, float32)`,
//! which it was exported with. Other noise would be as good, but then no
//! transcript could be compared with a known one.

/// Where the tail of the normal curve starts, and the area of each layer
/// (Marsaglia and Tsang's ziggurat with 256 layers).
const TAIL: f64 = 3.654_152_885_361_009;
const AREA: f64 = 0.004_928_673_233_974_658;
const LAYERS: usize = 256;
/// The random bits of a float.
const STEPS: f64 = (1 << 23) as f64;

/// Normally distributed numbers.
pub(super) struct Noise {
    /// Below this many steps a layer lies wholly under the curve.
    inside: [u32; LAYERS],
    width: [f32; LAYERS],
    height: [f32; LAYERS],
}

impl Noise {
    pub fn new() -> Noise {
        let curve = |x: f64| (-0.5 * x * x).exp();
        let mut noise = Noise {
            inside: [0; LAYERS],
            width: [0.0; LAYERS],
            height: [1.0; LAYERS],
        };
        // The bottom layer also covers the tail.
        noise.inside[0] = (TAIL * curve(TAIL) / AREA * STEPS).round() as u32;
        noise.width[0] = (AREA / curve(TAIL) / STEPS) as f32;
        let mut x = TAIL;
        for layer in (1..LAYERS).rev() {
            noise.width[layer] = (x / STEPS) as f32;
            noise.height[layer] = curve(x) as f32;
            if layer > 1 {
                let next = (-2.0 * (AREA / x + curve(x)).ln()).sqrt();
                noise.inside[layer] = (next / x * STEPS).round() as u32;
                x = next;
            }
        }
        noise
    }

    pub fn series(&self, seed: u32) -> impl Iterator<Item = f32> {
        let mut bits = Pcg64::new(seed);
        std::iter::repeat_with(move || self.draw(&mut bits))
    }

    fn draw(&self, bits: &mut Pcg64) -> f32 {
        loop {
            let drawn = bits.next();
            let (layer, sign, steps) = ((drawn & 0xff) as usize, drawn & 0x100, drawn >> 9);
            let x = steps as f32 * self.width[layer];
            let signed = |x: f32| if sign == 0 { x } else { -x };
            if steps < self.inside[layer] {
                return signed(x);
            }
            if layer == 0 {
                loop {
                    let out = -(1.0 / TAIL as f32) * (-bits.fraction()).ln_1p();
                    let up = -(-bits.fraction()).ln_1p();
                    if up + up > out * out {
                        let x = TAIL as f32 + out;
                        return if steps & 0x100 == 0 { x } else { -x };
                    }
                }
            }
            let (above, below) = (self.height[layer - 1], self.height[layer]);
            if f64::from((above - below) * bits.fraction() + below) < (-0.5 * f64::from(x) * f64::from(x)).exp() {
                return signed(x);
            }
        }
    }
}

/// NumPy's bit generator, PCG XSL RR 128/64, seeded through its `SeedSequence`.
struct Pcg64 {
    state: u128,
    step: u128,
    /// Each draw of 64 bits gives two of 32.
    half: Option<u32>,
}

impl Pcg64 {
    fn new(seed: u32) -> Pcg64 {
        let [state, step] = seed_words(seed);
        let step = (step << 1) | 1;
        let mut bits = Pcg64 {
            state: step.wrapping_add(state),
            step,
            half: None,
        };
        bits.advance();
        bits
    }

    fn advance(&mut self) {
        const MULTIPLIER: u128 = 0x2360_ed05_1fc6_5da4_4385_df64_9fcc_f645;
        self.state = self.state.wrapping_mul(MULTIPLIER).wrapping_add(self.step);
    }

    fn next(&mut self) -> u32 {
        if let Some(half) = self.half.take() {
            return half;
        }
        self.advance();
        let mixed = (self.state >> 64) as u64 ^ self.state as u64;
        let drawn = mixed.rotate_right((self.state >> 122) as u32);
        self.half = Some((drawn >> 32) as u32);
        drawn as u32
    }

    /// From 0 up to 1.
    fn fraction(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1 << 24) as f32
    }
}

/// A small seed spread over the 256 bits the generator starts from.
fn seed_words(seed: u32) -> [u128; 2] {
    let scramble = |value: u32, hash: &mut u32, multiplier: u32| {
        let value = value ^ *hash;
        *hash = hash.wrapping_mul(multiplier);
        let value = value.wrapping_mul(*hash);
        value ^ (value >> 16)
    };
    let mut hash = 0x43b0_d7e5;
    let mut pool = [seed, 0, 0, 0].map(|word| scramble(word, &mut hash, 0x931e_8875));
    for from in 0..pool.len() {
        for to in (0..pool.len()).filter(|to| *to != from) {
            let other = scramble(pool[from], &mut hash, 0x931e_8875);
            let mixed = pool[to]
                .wrapping_mul(0xca01_f9dd)
                .wrapping_sub(other.wrapping_mul(0x4973_f715));
            pool[to] = mixed ^ (mixed >> 16);
        }
    }
    let mut hash = 0x8b51_f9dd;
    let mut words = std::array::from_fn::<u32, 8, _>(|i| scramble(pool[i % 4], &mut hash, 0x58f3_8ded)).into_iter();
    // 64-bit words, each with its low half first; two of them, high first, make a number.
    let mut number = || {
        let [a, b, c, d] = std::array::from_fn(|_| u128::from(words.next().unwrap_or(0)));
        b << 96 | a << 64 | d << 32 | c
    };
    [number(), number()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_the_same_numbers_as_numpy() {
        let noise = Noise::new();
        // numpy.random.default_rng(n).standard_normal(n, dtype=float32): the last two and the sum.
        for (n, last, sum) in [
            (16_000, [0.282_829_94, 0.785_651_27], -122.192_704_592_373_06),
            (20_480, [0.125_482_92, -0.462_477_27], -226.088_233_371_336_4),
            (27_520, [0.374_444_75, 1.255_307_9], 4.142_234_601_302_334),
        ] {
            let drawn: Vec<f32> = noise.series(n).take(n as usize).collect();
            // One number out of step changes all that follow.
            assert_eq!(drawn[drawn.len() - 2..], last, "{n}");
            let got: f64 = drawn.iter().map(|x| f64::from(*x)).sum();
            assert!((got - sum).abs() < 1e-9, "{n}: {got}, not {sum}");
        }
    }
}
