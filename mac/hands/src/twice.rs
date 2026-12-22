//! One key pressed twice in a row, with nothing in between. No app does
//! anything with a modifier that comes alone, so this can mean the same in all
//! of them.

use crate::takeover::Touch;

const CONTROL: u64 = 0x4_0000;
/// It stays on for hours, and says nothing of what is pressed.
const CAPS_LOCK: u64 = 0x1_0000;

/// From when it goes down until it does so again, in seconds: as for a double
/// click.
const WITHIN: f64 = 0.5;

/// What became of the second time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Twice {
    Down,
    Up,
    /// Something else came with it: it was the beginning of a shortcut.
    Lost,
}

/// Control is easy to find, and nobody presses it alone.
#[derive(Default)]
pub(crate) struct ControlTwice {
    /// The modifiers that are down.
    down: u64,
    /// When it went down, and nothing else has happened since.
    first: Option<f64>,
    /// It is down for the second time.
    is_held: bool,
}

impl ControlTwice {
    /// `at`: in seconds.
    pub fn observe(&mut self, touch: Touch, at: f64) -> Option<Twice> {
        match touch {
            // A hand on its way to the keyboard bumps the mouse.
            Touch::Motion(_) => None,
            Touch::Modifiers(down) => self.modifiers(down & !CAPS_LOCK, at),
            Touch::Escape | Touch::Key | Touch::Mouse => self.lost(),
        }
    }

    fn modifiers(&mut self, down: u64, at: f64) -> Option<Twice> {
        match (std::mem::replace(&mut self.down, down), down) {
            // Keyboard remappers say it once more.
            (before, down) if before == down => None,
            (_, 0) => std::mem::take(&mut self.is_held).then_some(Twice::Up),
            (0, CONTROL) => {
                let first = self.first.take();
                self.is_held = first.is_some_and(|first| at - first <= WITHIN);
                if !self.is_held {
                    self.first = Some(at);
                }
                self.is_held.then_some(Twice::Down)
            }
            _ => self.lost(),
        }
    }

    fn lost(&mut self) -> Option<Twice> {
        self.first = None;
        std::mem::take(&mut self.is_held).then_some(Twice::Lost)
    }
}

#[cfg(test)]
mod tests {
    use freefall_system::Point;

    use super::*;

    const SHIFT: u64 = 0x2_0000;
    const DOWN: Touch = Touch::Modifiers(CONTROL);
    const UP: Touch = Touch::Modifiers(0);

    /// What comes of these, a tenth of a second apart.
    fn told(touches: &[Touch]) -> Vec<Twice> {
        let mut control = ControlTwice::default();
        let told = touches.iter().zip(1..);
        told.filter_map(|(touch, nth)| control.observe(*touch, f64::from(nth) / 10.0))
            .collect()
    }

    #[test]
    fn the_second_time_is_told_when_it_goes_down_and_up() {
        assert_eq!(told(&[DOWN, UP]), []);
        assert_eq!(told(&[DOWN, UP, DOWN]), [Twice::Down]);
        assert_eq!(told(&[DOWN, UP, DOWN, UP]), [Twice::Down, Twice::Up]);
        assert_eq!(
            told(&[DOWN, UP, DOWN, UP, DOWN, UP]),
            [Twice::Down, Twice::Up],
            "the third is a first again"
        );
        let again = [DOWN, UP, DOWN, UP, DOWN, UP, DOWN, UP];
        assert_eq!(told(&again), [Twice::Down, Twice::Up, Twice::Down, Twice::Up]);
    }

    #[test]
    fn the_second_comes_soon() {
        let mut control = ControlTwice::default();
        for (touch, at, says) in [
            (DOWN, 1.0, None),
            (UP, 1.1, None),
            (DOWN, 1.6, None),
            (UP, 1.7, None),
            (DOWN, 2.1, Some(Twice::Down)),
            // For as long as they talk.
            (UP, 9.0, Some(Twice::Up)),
        ] {
            assert_eq!(control.observe(touch, at), says, "at {at}");
        }
    }

    #[test]
    fn with_anything_else_it_is_a_shortcut() {
        for other in [Touch::Key, Touch::Mouse, Touch::Escape] {
            assert_eq!(told(&[DOWN, other, UP, DOWN, UP]), [], "{other:?}");
            assert_eq!(told(&[DOWN, UP, other, DOWN, UP]), [], "{other:?}");
            let lost = [Twice::Down, Twice::Lost];
            assert_eq!(told(&[DOWN, UP, DOWN, other, UP]), lost, "{other:?}");
        }
        let both = Touch::Modifiers(CONTROL | SHIFT);
        assert_eq!(told(&[DOWN, UP, both, UP]), []);
        assert_eq!(told(&[DOWN, UP, both, DOWN, UP]), [], "it was not alone");
        assert_eq!(told(&[DOWN, UP, DOWN, both, DOWN, UP]), [Twice::Down, Twice::Lost]);
    }

    #[test]
    fn what_says_nothing_of_the_key_does_not_count() {
        let moved = Touch::Motion(Point::new(1.0, 2.0));
        let twice = [Twice::Down, Twice::Up];
        assert_eq!(told(&[DOWN, moved, UP, moved, DOWN, moved, UP]), twice);
        assert_eq!(told(&[DOWN, DOWN, UP, UP, DOWN, DOWN, UP]), twice, "told once more");
        let (down, up) = (Touch::Modifiers(CONTROL | CAPS_LOCK), Touch::Modifiers(CAPS_LOCK));
        assert_eq!(told(&[down, up, down, up]), twice);
    }
}
