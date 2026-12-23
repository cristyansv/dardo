//! Where a card stands. Somebody reads it, so it stays there unless that hides
//! too much.

use freefall_system::Rect;

use crate::taken::Taken;

/// It goes elsewhere when it hides that much: any words, or half of a shape.
const TOO_MUCH: f64 = 0.5;

/// `By`: what decides where it goes at first, such as its display.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Standing<By> {
    /// `None`: it has no place yet.
    by: Option<By>,
    area: Rect,
}

impl<By: PartialEq> Standing<By> {
    pub fn nowhere() -> Standing<By> {
        Standing {
            by: None,
            area: Rect::default(),
        }
    }

    pub fn at(by: By, area: Rect) -> Standing<By> {
        Standing { by: Some(by), area }
    }

    pub fn area(&self) -> Rect {
        self.area
    }

    /// `best`: the place it would get now.
    pub fn stand(&mut self, by: By, taken: &Taken, best: impl FnOnce() -> Option<Rect>) -> Rect {
        let is_new = self.by.as_ref() != Some(&by);
        let hides = taken.hidden_by(self.area);
        if is_new || hides >= TOO_MUCH {
            let best = best().filter(|best| is_new || taken.hidden_by(*best) < hides);
            self.area = best.unwrap_or(self.area);
            self.by = Some(by);
        }
        self.area
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_moves_only_for_what_it_hides() {
        let [first, second] = [0.0, 100.0].map(|x| Rect::new(x, 0.0, 50.0, 20.0));
        let free = Taken::default();
        let taken = |shapes: &[Rect]| Taken {
            shapes: shapes.to_vec(),
            ..Taken::default()
        };
        let mut standing = Standing::nowhere();
        assert_eq!(standing.stand(1, &free, || Some(first)), first);
        assert_eq!(standing.stand(1, &free, || Some(second)), first, "it is being read");
        let partly = taken(&[Rect::new(30.0, 0.0, 50.0, 20.0)]);
        assert_eq!(
            standing.stand(1, &partly, || Some(second)),
            first,
            "most of that is seen"
        );
        assert_eq!(standing.stand(1, &taken(&[first]), || Some(second)), second);
        assert_eq!(standing.stand(1, &free, || Some(first)), second, "nor does it go back");
        let both = taken(&[first, second]);
        assert_eq!(standing.stand(1, &both, || Some(first)), second, "that is no better");
        assert_eq!(
            standing.stand(2, &both, || Some(first)),
            first,
            "it is about something else"
        );
        assert_eq!(standing.stand(2, &both, || None), first);
    }
}
