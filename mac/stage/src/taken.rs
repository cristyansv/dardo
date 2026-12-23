//! What is on a display already, which something new should not hide.

use freefall_system::Rect;

/// Between words and anything else with words on it.
const APART: f64 = 4.0;
/// Of a shape so much may be hidden: one still sees what it is around.
const A_LITTLE: f64 = 0.15;

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Taken {
    /// Where there is something to read.
    pub words: Vec<Rect>,
    /// What the agent shows with its lines, and where it acts.
    pub shapes: Vec<Rect>,
    /// The list of what the agent does, which is there to be read too.
    pub list: Option<Rect>,
}

impl Taken {
    /// How much of it something at that place hides. Words that it only touches
    /// count for more than a whole shape.
    pub fn hidden_by(&self, place: Rect) -> f64 {
        // Places are sums, and those are right to a hair.
        let near = place.grown(APART - 0.01);
        let share = |place: Rect, one: &Rect| place.common(*one).map(|common| common.surface() / one.surface());
        let words = self
            .words
            .iter()
            .chain(&self.list)
            .filter_map(|one| share(near, one))
            .map(|share| 1.0 + share);
        let shapes = self.shapes.iter().filter_map(|one| share(place, one));
        words.chain(shapes.filter(|share| *share > A_LITTLE)).sum()
    }

    /// The first place that hides nothing, or else the one that hides the
    /// least.
    pub fn best(&self, places: impl IntoIterator<Item = Rect>) -> Option<Rect> {
        let hidden = |place: &Rect| self.hidden_by(*place);
        places
            .into_iter()
            .min_by(|this, that| hidden(this).total_cmp(&hidden(that)))
    }

    /// Right beside the words that are there, the places nearest to `about`
    /// first.
    pub fn aside(&self, from: Rect, about: Rect) -> Vec<Rect> {
        let beside = |one: &Rect| {
            let one = one.grown(APART);
            [
                Rect {
                    y: one.y - from.h,
                    ..from
                },
                Rect {
                    y: one.bottom(),
                    ..from
                },
                Rect { x: one.right(), ..from },
                Rect {
                    x: one.x - from.w,
                    ..from
                },
            ]
        };
        let mut places: Vec<Rect> = self.words.iter().flat_map(beside).collect();
        places.sort_by(|this, that| gap(*this, about).total_cmp(&gap(*that, about)));
        places
    }
}

/// How far it is from one to the other.
fn gap(one: Rect, other: Rect) -> f64 {
    let across = (one.x - other.right()).max(other.x - one.right()).max(0.0);
    across.hypot((one.y - other.bottom()).max(other.y - one.bottom()).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: Rect = Rect::new(100.0, 100.0, 80.0, 26.0);

    #[test]
    fn words_that_are_touched_count_for_more_than_a_hidden_shape() {
        let taken = Taken {
            words: vec![WORDS],
            shapes: vec![Rect::new(300.0, 100.0, 50.0, 20.0)],
            list: Some(Rect::new(500.0, 100.0, 50.0, 20.0)),
        };
        let hidden = |x: f64, y: f64| taken.hidden_by(Rect::new(x, y, 60.0, 26.0));
        assert_eq!(hidden(184.0, 100.0), 0.0, "there is room between them");
        assert!(hidden(183.0, 100.0) > 1.0, "too near");
        assert_eq!(hidden(295.0, 95.0), 1.0);
        assert_eq!(hidden(345.0, 95.0), 0.0, "only a little of it");
        assert!(hidden(545.0, 95.0) > 1.0, "a list is words");
    }

    #[test]
    fn the_first_place_that_hides_nothing_is_the_best() {
        let taken = Taken {
            words: vec![WORDS],
            ..Taken::default()
        };
        let over = WORDS;
        let [free, other] = [200.0, 300.0].map(|x| Rect { x, ..WORDS });
        assert_eq!(taken.best([over, free, other]), Some(free));
        let half = Rect { x: 140.0, ..WORDS };
        assert_eq!(taken.best([over, half]), Some(half), "none is free");
        assert_eq!(taken.best([]), None);
    }

    #[test]
    fn words_go_aside_by_as_little_as_they_can() {
        let taken = Taken {
            words: vec![WORDS],
            ..Taken::default()
        };
        let from = Rect::new(170.0, 88.0, 60.0, 26.0);
        let places = taken.aside(from, Rect::new(200.0, 118.0, 0.0, 0.0));
        assert_eq!(places[0], Rect { x: 184.0, ..from }, "4 from it");
        assert_eq!(places[1], Rect { y: 130.0, ..from }, "12 from it");
        assert!(places.iter().all(|place| taken.hidden_by(*place) == 0.0));
    }
}
