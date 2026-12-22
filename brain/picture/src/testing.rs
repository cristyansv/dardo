//! A picture to test with.

use crate::{Area, Picture, RGB};

/// Gray by default, white inside `area`.
pub(crate) fn picture(width: usize, height: usize, area: Option<Area>) -> Picture {
    let white = |x, y| area.is_some_and(|a| (a.left..a.right).contains(&x) && (a.top..a.bottom).contains(&y));
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
    let rgb = pixels
        .flat_map(|(x, y)| [if white(x, y) { 255 } else { 90 }; RGB])
        .collect();
    Picture { width, height, rgb }
}
