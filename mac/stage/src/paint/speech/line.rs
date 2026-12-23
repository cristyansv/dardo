//! A line of what the companion says, and how its letters come in.

use std::ops::Range;
use std::time::Instant;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2_core_foundation::CGPoint;
use objc2_quartz_core::{CAGradientLayer, CALayer};

use crate::keys::Keys;
use crate::lettering::Letters;
use crate::paint::bar::Bar;
use crate::paint::canvas::{Canvas, cut, dye, locate};
use crate::paint::words::Words;
use crate::theme::WHITE;
use crate::underline::{Underline, grown};

/// Letters come in over so much of a line behind the caret, and light is on so
/// much of it.
const SOFT: f64 = 20.0;
const LIT: f64 = 150.0;

pub(super) struct Line {
    pub layer: Retained<CALayer>,
    /// All of it but the keys, which come as a whole.
    inside: Retained<CALayer>,
    pub width: f64,
    pub is_from_right: bool,
    comes: Comes,
    /// Each with the moment when the words over it are there.
    pub bars: Vec<(Bar, Option<Instant>)>,
    /// The keys in it, and where they end.
    pub keys: Option<(Retained<CALayer>, f64)>,
}

/// How far a line has come. The places are from its start.
#[derive(Debug, Clone, Copy)]
pub(super) struct Seen {
    /// Where its new letters begin, and where the caret is.
    pub from: f64,
    pub to: f64,
    /// How much of what is new has come, and how bright the light on it is.
    pub come: f64,
    pub light: f64,
}

enum Comes {
    /// All that is new fades in together.
    Softly(Retained<CAGradientLayer>),
    /// One letter after another, in a light of their own.
    Lit {
        /// Its letters come in where this ends.
        wipe: Retained<CAGradientLayer>,
        /// The same letters, lit.
        letters: Retained<CALayer>,
        light: Retained<CAGradientLayer>,
    },
}

impl Line {
    /// Its places are from its top left corner. `under`: the lines under it,
    /// and since when their words are there. `keys`: and the room for them.
    pub fn new(
        canvas: Canvas,
        words: &Words,
        width: f64,
        is_lit: bool,
        under: Vec<(Underline, Option<Instant>)>,
        keys: Option<(&Keys, Range<f64>)>,
    ) -> Line {
        let Letters { points, pitch, .. } = words.letters;
        let is_from_right = words.typeset().is_from_right();
        let place = Rect::new(0.0, 0.0, width, pitch);
        let [layer, inside] = [canvas.group(), canvas.group()];
        layer.addSublayer(&inside);
        let bars = under.into_iter().map(|(line, there)| (Bar::new(canvas, line), there));
        let bars: Vec<_> = bars.collect();
        for (bar, _) in &bars {
            inside.addSublayer(&bar.layer);
        }
        inside.addSublayer(&canvas.line(words, place));
        // Some letters reach out of their line, and none of them is cut.
        let across = |x: f64, wide: f64| Rect::new(x, -points, wide, pitch + 2.0 * points);
        let (from, to) = if is_from_right { (1.0, 0.0) } else { (0.0, 1.0) };
        let gradient = |area: Rect, colours: &[_]| canvas.gradient(area, colours, (from, 0.5), (to, 0.5));
        let comes = if is_lit {
            let letters = canvas.group();
            let fresh = canvas.look.fresh();
            let colours = [fresh[0].faded(0.0), fresh[0], fresh[1], fresh[2], fresh[3]];
            let light = gradient(across(0.0, LIT), &colours);
            letters.addSublayer(&light);
            cut(&letters, &canvas.stencil(words, place));
            inside.addSublayer(&letters);
            let long = width + SOFT + points;
            let wipe = gradient(across(0.0, long), &[WHITE, WHITE, WHITE.faded(0.0)]);
            locate(&wipe, &[0.0, 1.0 - SOFT / long, 1.0]);
            Comes::Lit { wipe, letters, light }
        } else {
            Comes::Softly(gradient(across(-points, width + 2.0 * points), &[]))
        };
        let keys = keys.map(|(keys, room)| {
            let keys = canvas.keys(keys, Rect::new(room.start, 0.0, room.end - room.start, pitch));
            layer.addSublayer(&keys);
            (keys, room.end)
        });
        Line {
            layer,
            inside,
            width,
            is_from_right,
            comes,
            bars,
            keys,
        }
    }

    /// Where the next letter begins, so far from the first one.
    pub fn next(&self, along: f64) -> f64 {
        if self.is_from_right { self.width - along } else { along }
    }

    /// So much of its way up, out of the glass. It has faded before it gets
    /// there.
    pub fn go(&self, share: f64) {
        let left = 1.0 - share.clamp(0.0, 1.0);
        self.layer.setOpacity((left * left) as f32);
    }

    pub fn show(&self, seen: Seen, now: Instant) {
        for (bar, there) in &self.bars {
            bar.show(grown(*there, now));
        }
        let mask = match &self.comes {
            Comes::Softly(mask) => {
                let is_there = seen.come >= 1.0 || seen.from >= self.width;
                (!is_there).then(|| {
                    // The glass opens first: none of them is cut at its edge.
                    let new = WHITE.faded(seen.come * seen.come);
                    dye(mask, &[WHITE, WHITE, new, new]);
                    let long = mask.bounds().size.width;
                    let from = (seen.from.max(0.0) + (long - self.width) / 2.0) / long;
                    // Before its first letter there is nothing that was there.
                    let from = if seen.from <= 0.0 { 0.0 } else { from };
                    locate(mask, &[0.0, from, from, 1.0]);
                    mask
                })
            }
            Comes::Lit { wipe, letters, light } => {
                self.layer.setHidden(seen.to <= 0.0);
                let is_lit = seen.light > 0.0 && seen.to - LIT < self.width;
                letters.setHidden(!is_lit);
                letters.setOpacity(seen.light as f32);
                self.move_to(light, seen.to + 6.0 - LIT / 2.0);
                // When the caret has come to the end, the last letters still do.
                let end = seen.to + SOFT * (4.0 * (1.0 - seen.light)).min(1.0);
                if let Some((keys, to)) = &self.keys {
                    // As a letter does, once the caret is behind all of them.
                    keys.setOpacity(((end - to) / SOFT).clamp(0.0, 1.0) as f32);
                }
                (end < self.width + SOFT).then(|| {
                    self.move_to(wipe, end - wipe.bounds().size.width / 2.0);
                    wipe
                })
            }
        };
        match mask {
            Some(mask) => cut(&self.inside, mask),
            // SAFETY: a layer needs no mask.
            None => unsafe { self.inside.setMask(None) },
        }
    }

    /// The middle of something, so far from its start.
    fn move_to(&self, layer: &CALayer, along: f64) {
        layer.setPosition(CGPoint::new(self.next(along), layer.position().y));
    }
}
