//! The colours of what Freefall shows.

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
    Glow::new(BLACK.faded(0.16), 9.0, 6.0),
    Glow::new(BLACK.faded(0.10), 1.0, 1.0),
];

impl Glow {
    pub const fn new(colour: Colour, radius: f64, down: f64) -> Glow {
        Glow { colour, radius, down }
    }
}

impl Look {
    fn pick(self, light: u32, dark: u32) -> Colour {
        Colour::hex(if self.is_dark { dark } else { light })
    }

    /// Freefall's own.
    pub fn orange(self) -> Colour {
        self.pick(0xFF6233, 0xFF7246)
    }

    pub fn sky(self) -> Colour {
        self.pick(0x5E9BFF, 0x7EAFFF)
    }

    /// It waits.
    pub fn amber(self) -> Colour {
        self.pick(0xF2A600, 0xFFBB2E)
    }

    pub fn red(self) -> Colour {
        self.pick(0xE3365A, 0xFF5577)
    }

    pub fn green(self) -> Colour {
        self.pick(0x1FA971, 0x38C98B)
    }

    /// Of words.
    pub fn ink(self) -> Colour {
        self.pick(0x15171C, 0xF3F4F7)
    }

    pub fn pale_ink(self) -> Colour {
        self.pick(0x5A606C, 0xA4A9B5)
    }

    /// What words are on.
    pub fn surface(self) -> Colour {
        self.pick(0xFFFFFF, 0x1D1F26)
    }

    /// What code is on.
    pub fn sunken(self) -> Colour {
        self.pick(0xF2F3F5, 0x15171C)
    }

    /// Around a surface, and how wide.
    pub fn edge(self) -> (Colour, f64) {
        match self {
            Look { is_strong: true, .. } => (self.ink().faded(0.35), 1.0),
            Look { is_dark: true, .. } => (WHITE.faded(0.09), 0.5),
            _ => (self.ink().faded(0.10), 0.5),
        }
    }

    /// From one part of a surface to the next.
    pub fn divider(self) -> Colour {
        self.pick(0x15171C, 0xFFFFFF).faded(0.16)
    }

    /// The companion's, from its tip to its far side.
    pub fn body(self, mood: Mood) -> [Colour; 3] {
        match mood {
            Mood::Asking | Mood::Paused => [self.amber().faded(0.85), self.amber(), self.pick(0xD48A00, 0xE8A010)],
            Mood::Error => [self.red().faded(0.85), self.red(), self.red()],
            _ => [
                self.pick(0xFF8F61, 0xFF9C73),
                self.orange(),
                self.pick(0xE34A1C, 0xF0582B),
            ],
        }
    }

    pub fn glow(self, mood: Mood) -> Glow {
        match mood {
            Mood::Asking | Mood::Paused => Glow::new(self.amber().faded(0.45), 7.0, 4.0),
            Mood::Error => Glow::new(self.red().faded(0.40), 6.0, 4.0),
            Mood::Working => Glow::new(self.orange().faded(0.55), 10.0, 6.0),
            _ => Glow::new(self.orange().faded(0.40), 6.0, 4.0),
        }
    }

    /// Before the word that says the mood.
    pub fn dot(self, mood: Mood) -> Colour {
        match mood {
            Mood::Asking | Mood::Paused => self.amber(),
            Mood::Error => self.red(),
            Mood::Done => self.green(),
            _ => self.orange(),
        }
    }
}
