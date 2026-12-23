//! The colours of what Freefall shows over the screen.

use crate::brand::{self, Pair, Tint};
use crate::choices::TextSize;
use crate::colour::Colour;
use crate::mood::Mood;

/// How the user wants things to look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Look {
    pub is_dark: bool,
    /// Increase Contrast.
    pub is_strong: bool,
    /// Reduce Motion.
    pub is_still: bool,
    /// Reduce Transparency.
    pub is_opaque: bool,
    /// Of an answer, and of all that the companion says and asks.
    pub text_size: TextSize,
}

/// A light around something, or a shadow under it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Glow {
    pub colour: Colour,
    pub radius: f64,
    /// How far down it lies.
    pub down: f64,
}

pub(crate) const BLACK: Colour = Colour::hex(0x000000);
pub(crate) const WHITE: Colour = Colour::hex(0xFFFFFF);
/// Under what lies on the screen: a wide one, and one that shows its edge.
pub(crate) const SHADOWS: [Glow; 2] = [
    Glow::new(BLACK.faded(0.22), 16.0, 10.0),
    Glow::new(BLACK.faded(0.14), 2.0, 1.0),
];

impl Glow {
    pub const fn new(colour: Colour, radius: f64, down: f64) -> Glow {
        Glow { colour, radius, down }
    }
}

impl Look {
    fn pick(self, [light, dark]: Pair) -> Colour {
        Colour::hex(if self.is_dark { dark } else { light })
    }

    pub fn tint(self, (colour, share): Tint) -> Colour {
        self.pick(colour).faded(share[usize::from(self.is_dark)])
    }

    pub fn accent(self) -> Colour {
        self.pick(brand::ACCENT)
    }

    /// Of words.
    pub fn ink(self) -> Colour {
        self.pick(brand::INK)
    }

    /// Of the words of an answer.
    pub fn answer(self) -> Colour {
        self.pick(brand::ANSWER)
    }

    /// Of what that is about.
    pub fn stressed(self) -> Colour {
        self.pick(brand::STRESSED)
    }

    /// Of what they asked for meanwhile, and waits.
    pub fn added(self) -> Colour {
        self.pick(brand::ADDED)
    }

    /// Of what did not work.
    pub fn wrong(self) -> Colour {
        self.pick(brand::WRONG)
    }

    /// Of what is over, and of a ring that waits to be ticked off.
    pub fn pale(self) -> Colour {
        self.pick(brand::PALE_INK)
    }

    /// Of the line under that, from its first letter to its last.
    pub fn underline(self) -> [Colour; 4] {
        brand::UNDER.map(|part| self.pick(part))
    }

    /// What words are on where nothing blurs the screen behind them.
    pub fn surface(self) -> Colour {
        self.pick(brand::SURFACE)
    }

    /// Whether the screen shows through what words are on.
    pub fn is_glass(self) -> bool {
        !self.is_opaque && !self.is_strong
    }

    /// Over the blurred screen, from its top to its bottom: enough of it that
    /// words can be read over anything.
    pub fn glass(self) -> [Colour; 2] {
        match self {
            look if !look.is_glass() => [look.surface(); 2],
            Look { is_dark: true, .. } => [Colour::hex(0x262834).faded(0.74), Colour::hex(0x0D0E14).faded(0.74)],
            _ => [Colour::hex(0xFFFFFF).faded(0.80), Colour::hex(0xF3F4FC).faded(0.68)],
        }
    }

    /// Where the screen is not blurred, but shines through a little.
    pub fn plate(self) -> [Colour; 2] {
        match self {
            look if !look.is_glass() => [look.surface(); 2],
            Look { is_dark: true, .. } => [Colour::hex(0x23252F).faded(0.95), Colour::hex(0x14151D).faded(0.95)],
            _ => [Colour::hex(0xFFFFFF).faded(0.96), Colour::hex(0xF4F5FC).faded(0.95)],
        }
    }

    /// What the agent draws with, from one end of a line to the other: its
    /// light, or the colour that it wants.
    pub fn pen(self, colour: Option<Colour>) -> [Colour; 4] {
        colour.map_or(brand::PEN.map(Colour::hex), |colour| [colour; 4])
    }

    /// Under a few letters, and what they are written with.
    pub fn fill(self, colour: Option<Colour>) -> ([Colour; 2], Colour) {
        match colour {
            Some(colour) => ([colour; 2], colour.ink()),
            None => (brand::FILL.map(Colour::hex), WHITE),
        }
    }

    /// The light on the edge of glass, from its top to its bottom.
    pub fn rim(self) -> [Colour; 3] {
        match self.is_dark {
            true => [0.36, 0.08, 0.18],
            false => [0.95, 0.35, 0.70],
        }
        .map(|share| WHITE.faded(share))
    }

    /// Around that, against what is as light or as dark.
    pub fn edge(self) -> (Colour, f64) {
        match self {
            Look { is_strong: true, .. } => (self.ink().faded(0.60), 1.0),
            Look { is_dark: true, .. } => (BLACK.faded(0.45), 0.5),
            _ => (BLACK.faded(0.14), 0.5),
        }
    }

    /// What code is on.
    pub fn sunken(self) -> Colour {
        self.ink().faded(0.06)
    }

    /// From one part of a surface to the next.
    pub fn divider(self) -> Colour {
        self.ink().faded(0.14)
    }

    /// Under words that are still new, from the oldest letter to the newest.
    pub fn fresh(self) -> [Colour; 4] {
        match self.is_dark {
            true => [0xC9BCFF, 0xA9A4FF, 0x86C5FF, 0xC8F6FF],
            false => [0x8A5CFF, 0x6A5BFF, 0x2F6BFF, 0x0096D6],
        }
        .map(Colour::hex)
    }

    /// The dart's, from its tip to its tail.
    pub fn light(self, mood: Mood) -> [Colour; 5] {
        match mood {
            Mood::Asking => brand::WAITS,
            Mood::Error | Mood::Offline | Mood::StillOffline => brand::FAILED,
            Mood::Paused => brand::OFF,
            _ => brand::LIGHT,
        }
        .map(Colour::hex)
    }

    /// Around the dart: near it, and farther out.
    pub fn halo(self, mood: Mood) -> [Colour; 2] {
        let [_, near, middle, far, end] = self.light(mood);
        match mood {
            Mood::Paused => [near.faded(0.0), near.faded(0.0)],
            Mood::Idle | Mood::Waking => [middle.faded(0.30), far.faded(0.22)],
            Mood::Asking | Mood::Error | Mood::Offline => [middle.faded(0.60), end.faded(0.40)],
            Mood::StillOffline => [middle.faded(0.30), end.faded(0.20)],
            _ => [near.faded(0.60), far.faded(0.45)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::contrast;

    /// What one sees of something that shines through.
    fn over(this: Colour, ground: Colour) -> Colour {
        let part = |top: f64, under: f64| top * this.a + under * (1.0 - this.a);
        Colour {
            r: part(this.r, ground.r),
            g: part(this.g, ground.g),
            b: part(this.b, ground.b),
            a: 1.0,
        }
    }

    #[test]
    fn words_can_be_read_whatever_is_behind_the_glass() {
        for is_dark in [false, true] {
            let look = Look {
                is_dark,
                ..Look::default()
            };
            for ground in [BLACK, WHITE] {
                for glass in look.glass() {
                    let words = contrast(look.ink(), over(glass, ground));
                    assert!(words >= 5.5, "{is_dark} over {ground:?}: {words}");
                }
            }
            for fresh in look.fresh() {
                let fresh = contrast(fresh, look.surface());
                assert!(fresh >= 3.0, "{is_dark}: {fresh}");
            }
        }
    }

    #[test]
    fn who_wants_no_glass_gets_none() {
        let plain = Look::default();
        assert!(plain.glass().iter().all(|glass| glass.a < 1.0));
        for look in [
            Look {
                is_opaque: true,
                ..plain
            },
            Look {
                is_strong: true,
                ..plain
            },
        ] {
            assert_eq!((look.is_glass(), look.glass()), (false, [look.surface(); 2]));
        }
    }
}
