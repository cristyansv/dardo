//! How rows lie below each other: which on a plate together, and how far each
//! is from the next.

use std::ops::Range;

use crate::page::{Gap, Ground};

/// From the edge of a plate to its first row, and to its last one.
pub const EDGE: f64 = 8.0;

/// What the rows of a page lie on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lie {
    /// On plates, but for those that say otherwise.
    Plates,
    /// On the window itself, and a line is where something else begins.
    Menu,
}

/// Of a page.
#[derive(Debug, PartialEq, Default)]
pub struct Laid {
    /// The first row of each plate, and the one after its last.
    pub plates: Vec<Range<usize>>,
    /// The rows with a line between them and the next one.
    pub lined: Vec<usize>,
    /// Between a row and the next one.
    pub gaps: Vec<f64>,
    /// Over the first row, and under the last one: a plate goes beyond them.
    pub ends: [f64; 2],
}

pub fn lay(rows: &[(Ground, Gap)], lie: Lie) -> Laid {
    let mut laid = Laid::default();
    if lie == Lie::Menu {
        for (place, (_, gap)) in rows.iter().enumerate().skip(1) {
            laid.gaps.push(in_a_menu(*gap));
            if *gap == Gap::Wide {
                laid.lined.push(place - 1);
            }
        }
        return laid;
    }
    let is_on_one = |row: &(Ground, Gap)| row.0 == Ground::Plate;
    for (place, row) in rows.iter().enumerate() {
        let before = place.checked_sub(1).map(|before| &rows[before]);
        let goes_on = before.is_some_and(is_on_one) && is_on_one(row) && row.1 != Gap::Wide;
        if goes_on {
            laid.gaps.push(if row.1 == Gap::None { 0.0 } else { 2.0 * EDGE });
            if row.1 == Gap::Usual {
                laid.lined.push(place - 1);
            }
        } else if let Some(before) = before {
            let edges = [is_on_one(before), is_on_one(row)];
            laid.gaps.push(apart(edges, row.1));
        }
        match laid.plates.last_mut() {
            Some(plate) if goes_on => plate.end = place + 1,
            _ if is_on_one(row) => laid.plates.push(place..place + 1),
            _ => {}
        }
    }
    let beyond = |row: Option<&(Ground, Gap)>| if row.is_some_and(is_on_one) { EDGE } else { 0.0 };
    laid.ends = [beyond(rows.first()), beyond(rows.last())];
    laid
}

/// Its rows are so high that they need nothing between them.
fn in_a_menu(gap: Gap) -> f64 {
    match gap {
        Gap::None => 0.0,
        Gap::Usual => 2.0,
        Gap::Wide => 9.0,
    }
}

/// `edges`: whether the one above and the one below lie on a plate.
fn apart(edges: [bool; 2], gap: Gap) -> f64 {
    let between = match (edges, gap) {
        (_, Gap::None) => 2.0,
        ([false, false], _) => 10.0,
        ([_, true], _) => 14.0,
        ([true, false], _) => 18.0,
    };
    let around = edges.iter().filter(|is_on_one| **is_on_one).count();
    between + EDGE * around as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const TITLE: (Ground, Gap) = (Ground::Window, Gap::Usual);
    const ROW: (Ground, Gap) = (Ground::Plate, Gap::Usual);
    const CLOSE: (Ground, Gap) = (Ground::Plate, Gap::None);
    const APART: (Ground, Gap) = (Ground::Plate, Gap::Wide);

    #[test]
    fn rows_lie_on_one_plate_until_something_else_begins() {
        let rows = [TITLE, ROW, ROW, CLOSE, APART, TITLE, ROW, CLOSE, CLOSE];
        let laid = lay(&rows, Lie::Plates);
        assert_eq!(laid.plates, [1..4, 4..5, 6..9]);
        assert_eq!(laid.lined, [1], "not over what is about the row above it");
        assert_eq!(laid.gaps.len(), rows.len() - 1);
        assert_eq!(laid.ends, [0.0, EDGE], "it ends with a plate");
    }

    #[test]
    fn what_is_about_the_row_above_is_close_to_it() {
        let about = (Ground::Window, Gap::None);
        let laid = lay(&[TITLE, about, TITLE], Lie::Plates);
        assert!(laid.plates.is_empty() && laid.lined.is_empty());
        let [close, usual] = laid.gaps[..] else {
            panic!("two gaps between three rows");
        };
        assert!(close < usual, "{:?}", laid.gaps);
        assert_eq!(lay(&[], Lie::Plates), Laid::default());
    }

    #[test]
    fn in_a_menu_a_line_is_where_something_else_begins() {
        let laid = lay(&[ROW, APART, CLOSE, APART, CLOSE], Lie::Menu);
        assert!(laid.plates.is_empty());
        assert_eq!(laid.lined, [0, 2]);
        let [wide, close, ..] = laid.gaps[..] else {
            panic!("four gaps between five rows");
        };
        assert!(close == 0.0 && wide > 0.0, "{:?}", laid.gaps);
        assert_eq!(laid.gaps, [wide, close, wide, close]);
    }
}
