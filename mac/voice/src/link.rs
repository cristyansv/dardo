//! Whether a wireless headset has hung up.

/// It answers as soon as this, and is never without a sound for so long.
const SECONDS: usize = 2;

/// What came since it was called. It does not say when it hangs up: it gives
/// nothing but zeros from then on, where one that listens gives the sound of
/// the room.
///
/// Some give zeros whenever nobody talks. They begin like that, too.
#[derive(Debug, Default)]
pub struct Link {
    /// Samples, each of these.
    long: usize,
    heard: usize,
    zeros: usize,
    has_answered: bool,
}

impl Link {
    pub fn new(rate: u32) -> Link {
        Link {
            long: SECONDS * rate as usize,
            heard: 0,
            zeros: 0,
            has_answered: false,
        }
    }

    pub fn hears(&mut self, sound: &[f32]) {
        let last = sound.iter().rposition(|sample| *sample != 0.0);
        self.zeros = last.map_or(self.zeros + sound.len(), |last| sound.len() - last - 1);
        self.has_answered |= last.is_some() && self.heard < self.long;
        self.heard += sound.len();
    }

    /// Never when it has not answered: calling it once more would change
    /// nothing.
    pub fn is_over(&self) -> bool {
        self.has_answered && self.zeros >= self.long
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_over(sounds: &[(f32, usize)]) -> bool {
        let mut link = Link::new(100);
        for (sample, count) in sounds {
            for sound in vec![*sample; *count].chunks(7) {
                link.hears(sound);
            }
        }
        link.is_over()
    }

    #[test]
    fn it_is_over_after_two_seconds_of_nothing_but_zeros() {
        assert!(!is_over(&[(0.1, 50), (0.0, 199)]));
        assert!(is_over(&[(0.1, 50), (0.0, 200)]));
        assert!(!is_over(&[(0.1, 50), (0.0, 200), (-0.1, 1)]));
        // It takes a moment to answer.
        assert!(is_over(&[(0.0, 150), (0.1, 5), (0.0, 200)]));
    }

    #[test]
    fn who_never_answered_does_not_hang_up() {
        assert!(!is_over(&[(0.0, 1_000)]));
    }

    #[test]
    fn who_gives_zeros_while_nobody_talks_does_not_hang_up() {
        assert!(!is_over(&[(0.0, 300), (0.1, 500), (0.0, 1_000)]));
    }
}
