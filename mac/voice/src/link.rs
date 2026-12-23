//! The link to a wireless headset: it comes up, and the headset may hang up.

/// It answers as soon as this, and is never without a sound for so long.
const SECONDS: usize = 2;
/// No link takes so long to come up. Whoever gives nothing but zeros after it
/// gives them until somebody talks, and nobody talks to one that does not
/// listen.
const COMES_UP_MS: usize = 1_500;
/// When one that gave no sound at all is called again, each time later. The
/// Mac was just taking its last call down, for example. More calls would help
/// nobody.
const UNANSWERED: [usize; 3] = [3, 6, 12];

/// What came since it was called. It does not say when it hangs up: it gives
/// nothing but zeros from then on, where one that listens gives the sound of
/// the room.
///
/// Some give zeros whenever nobody talks. They begin like that, too.
#[derive(Debug, Default)]
pub struct Link {
    /// Samples in a second.
    rate: usize,
    /// Samples, both of these.
    heard: usize,
    zeros: usize,
    has_answered: bool,
    /// How many calls before this one brought no sound.
    in_vain: usize,
}

impl Link {
    pub fn new(rate: u32) -> Link {
        Link {
            rate: rate as usize,
            ..Link::default()
        }
    }

    /// The same one is called once more.
    pub fn again(&self, rate: u32) -> Link {
        Link {
            in_vain: if self.is_silent() { self.in_vain + 1 } else { 0 },
            ..Link::new(rate)
        }
    }

    pub fn hears(&mut self, sound: &[f32]) {
        let last = sound.iter().rposition(|sample| *sample != 0.0);
        self.zeros = last.map_or(self.zeros + sound.len(), |last| sound.len() - last - 1);
        self.has_answered |= last.is_some() && self.heard < SECONDS * self.rate;
        self.heard += sound.len();
    }

    /// What they say to it is heard by now. Before that it gives zeros.
    pub fn is_up(&self) -> bool {
        !self.is_silent() || self.heard * 1_000 >= COMES_UP_MS * self.rate
    }

    pub fn is_over(&self) -> bool {
        let is_late = |after: &usize| self.is_silent() && self.heard >= after * self.rate;
        match self.has_answered {
            true => self.zeros >= SECONDS * self.rate,
            false => UNANSWERED.get(self.in_vain).is_some_and(is_late),
        }
    }

    /// Not one sound came.
    fn is_silent(&self) -> bool {
        self.zeros == self.heard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hears(mut link: Link, sounds: &[(f32, usize)]) -> Link {
        for (sample, count) in sounds {
            for sound in vec![*sample; *count].chunks(7) {
                link.hears(sound);
            }
        }
        link
    }

    fn is_over(sounds: &[(f32, usize)]) -> bool {
        hears(Link::new(100), sounds).is_over()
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
    fn who_does_not_answer_is_called_again_three_times() {
        let mut link = Link::new(100);
        for seconds in [3, 6, 12] {
            link = hears(link, &[(0.0, seconds * 100 - 1)]);
            assert!(!link.is_over(), "before {seconds} s");
            link = hears(link, &[(0.0, 1)]);
            assert!(link.is_over(), "after {seconds} s");
            link = link.again(100);
        }
        link = hears(link, &[(0.0, 10_000)]);
        assert!(!link.is_over());
        // It answers now, and hangs up later: that is another matter.
        link = hears(link.again(100), &[(0.1, 50), (0.0, 200)]);
        assert!(link.is_over());
        assert!(hears(link.again(100), &[(0.0, 300)]).is_over());
    }

    #[test]
    fn it_is_up_with_the_first_sound_or_after_a_second_and_a_half() {
        let is_up = |sounds: &[(f32, usize)]| hears(Link::new(100), sounds).is_up();
        assert!(!is_up(&[]) && !is_up(&[(0.0, 149)]));
        assert!(is_up(&[(0.0, 149), (1e-7, 1)]));
        assert!(is_up(&[(0.0, 150)]), "some give zeros until somebody talks");
        assert!(is_up(&[(0.1, 1), (0.0, 100)]), "that is a pause");
        let again = hears(Link::new(100), &[(0.1, 50), (0.0, 200)]).again(100);
        assert!(!again.is_up(), "it was called once more");
    }

    #[test]
    fn who_gives_zeros_while_nobody_talks_does_not_hang_up() {
        assert!(!is_over(&[(0.0, 299), (0.1, 500), (0.0, 1_000)]));
    }
}
